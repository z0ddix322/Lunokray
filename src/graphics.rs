//! Only one layered window. Both the pixel buffer and its desktop rectangle stay fixed.
//! Draw all layers off screen, then submit their common frame in a single call.
#![allow(unsafe_op_in_unsafe_fn)]
mod frame;
#[path = "glass.rs"]
mod glass;
#[cfg(test)]
#[path = "glass/glass_colors.rs"]
mod glass_colors;
mod joins;
mod liquid;
use crate::{
    edit::{self, Editor, FieldMap},
    layout::Place,
    ui::*,
};
use std::{collections::HashMap, mem::size_of, ptr::null_mut, sync::Arc};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{Error, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

fn point(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn color(c: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((c >> 16) & 255) as f32 / 255.,
        g: ((c >> 8) & 255) as f32 / 255.,
        b: (c & 255) as f32 / 255.,
        a: (c >> 24) as f32 / 255.,
    }
}
fn rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}
fn rounded(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let d = radius.max(0.).min(r.w * 0.5).min(r.h * 0.5);
    D2D1_ROUNDED_RECT {
        rect: rect(r),
        radiusX: d,
        radiusY: d,
    }
}
fn format() -> D2D1_PIXEL_FORMAT {
    D2D1_PIXEL_FORMAT {
        format: DXGI_FORMAT_B8G8R8A8_UNORM,
        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
    }
}

pub struct Layer {
    pub bmp: ID2D1Bitmap,
    pub ui: Ui,
    pub pad: f32,
    pub fields: HashMap<String, FieldMap>,
}
impl Layer {
    pub fn hit(&self, p: Place, x: f32, y: f32) -> Option<(String, String, Rect)> {
        let r = p.rect();
        if p.alpha < 0.7 || !r.contains(x, y) {
            return None;
        }
        let (sx, sy) = (
            p.w / (self.ui.width + 2. * self.pad),
            p.h / (self.ui.height + 2. * self.pad),
        );
        let lx = (x - p.x) / sx - self.pad;
        let ly = (y - r.y) / sy - self.pad;
        self.ui
            .hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(lx, ly))
            .map(|h| {
                (
                    h.id.clone(),
                    h.tip.clone(),
                    Rect::new(
                        p.x + (h.rect.x + self.pad) * sx,
                        r.y + (h.rect.y + self.pad) * sy,
                        h.rect.w * sx,
                        h.rect.h * sy,
                    ),
                )
            })
    }
    pub fn value(&self, which: &str) -> Option<&str> {
        self.ui.ops.iter().find_map(|op| {
            if let Draw::Field(_, id, v, ..) = op {
                if id == which { Some(v.as_str()) } else { None }
            } else {
                None
            }
        })
    }
}
struct Section(HANDLE);
impl Drop for Section {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
pub struct Surface {
    // Surface::drop removes the bitmap before this handle is closed.
    _section: Option<Section>,
    dc: HDC,
    old: HGDIOBJ,
    dib: HBITMAP,
    bits: *const u8,
    pub size: SIZE,
    pub origin: POINT,
    pub dpi: f32,
}
impl Surface {
    // A CPU DC target copies its full offscreen bitmap into the DIB at
    // EndDraw, even when only a small player was clipped in. Give the
    // Windows Imaging Component and GDI two views of one *unnamed*,
    // page-file-backed surface. Positions, DPI and colour rounding never
    // change between partial and full draws. Small popups keep the DC path.
    unsafe fn shared(
        factory: &ID2D1Factory,
        options: &D2D1_RENDER_TARGET_PROPERTIES,
        width: i32,
        height: i32,
        left: i32,
        top: i32,
        scale: f32,
    ) -> Result<(Self, ID2D1RenderTarget)> {
        use windows::Win32::{
            Graphics::Imaging::{
                GUID_WICPixelFormat32bppPBGRA, WICCreateBitmapFromSectionEx,
                WICSectionAccessLevelReadWrite,
            },
            System::Memory::{CreateFileMappingW, PAGE_READWRITE},
        };
        let stride = u32::try_from(width)
            .ok()
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        let size = u32::try_from(height)
            .ok()
            .and_then(|n| n.checked_mul(stride))
            .filter(|&bytes| bytes > 0 && bytes <= i32::MAX as u32)
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        let section = Section(CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            size,
            None,
        )?);
        let bitmap = WICCreateBitmapFromSectionEx(
            width as u32,
            height as u32,
            &GUID_WICPixelFormat32bppPBGRA,
            section.0,
            stride,
            0,
            WICSectionAccessLevelReadWrite,
        )?;
        let rt = factory.CreateWicBitmapRenderTarget(&bitmap, options)?;
        let surface = Self::new(width, height, left, top, scale, Some(section))?;
        Ok((surface, rt))
    }
    unsafe fn new(
        width: i32,
        height: i32,
        left: i32,
        top: i32,
        dpi: f32,
        section: Option<Section>,
    ) -> Result<Self> {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return Err(Error::from_thread());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = null_mut();
        let dib = match CreateDIBSection(
            Some(dc),
            &info,
            DIB_RGB_COLORS,
            &mut pixels,
            section.as_ref().map(|m| m.0),
            0,
        ) {
            Ok(d) => d,
            Err(e) => {
                let _ = DeleteDC(dc);
                return Err(e);
            }
        };
        let old = SelectObject(dc, dib.into());
        Ok(Self {
            _section: section,
            dc,
            dib,
            old,
            bits: pixels.cast(),
            size: SIZE {
                cx: width,
                cy: height,
            },
            origin: POINT { x: left, y: top },
            dpi,
        })
    }
    pub fn pixels(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.size.cx * self.size.cy * 4) as usize) }
    }
    pub fn show(&self, hwnd: HWND, dirty: Option<&RECT>) -> Result<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            if let Some(r) = dirty {
                let origin = POINT::default();
                let info = UPDATELAYEREDWINDOWINFO {
                    cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                    pptDst: &self.origin,
                    psize: &self.size,
                    hdcSrc: self.dc,
                    pptSrc: &origin,
                    pblend: &blend,
                    dwFlags: ULW_ALPHA,
                    prcDirty: r,
                    ..Default::default()
                };
                if UpdateLayeredWindowIndirect(hwnd, &info).as_bool() {
                    return Ok(());
                }
            }
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&self.origin),
                Some(&self.size),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.dib.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
type FontKey = (u32, u16, bool, bool, bool, crate::i18n::Language);
/// Destination density can differ along the axes by a fraction of a pixel
/// after the layout fits a compact taskbar or a partially scaled monitor.
#[derive(Clone, Copy)]
struct PixelGrid {
    x: f32,
    y: f32,
    pad: f32,
}
impl PixelGrid {
    fn icon(self, r: Rect) -> (Rect, u32) {
        let side = (r.w * self.x).min(r.h * self.y).round().clamp(1., 512.);
        let position = |v: f32, w: f32, s: f32| {
            let at = (v + self.pad + w * 0.5) * s - side * 0.5;
            // A button near the right edge can accumulate a few ULPs when
            // its strip offset and monitor scale are applied. Resolve ties
            // consistently to within half a thousandth of a physical pixel.
            (at + 0.0005).round() / s - self.pad
        };
        (
            Rect::new(
                position(r.x, r.w, self.x),
                position(r.y, r.h, self.y),
                side / self.x,
                side / self.y,
            ),
            side as u32,
        )
    }
    // Move continuously between two pixel-aligned endpoints. Reuse the
    // larger filtered icon throughout the zoom instead of rounding every
    // intermediate width or creating a texture for every animation frame.
    fn zoom(self, r: Rect, zoom: IconZoom) -> (Rect, u32) {
        let t = ((r.w - zoom.rest) / (zoom.peak - zoom.rest)).clamp(0., 1.);
        // Reconstruct the fixed anchors before snapping. Rounding the moving
        // centre on every frame introduces one-pixel jumps on fractional DPI.
        let centre_x = r.x + r.w * 0.5;
        let base_y = r.y + r.h * 0.5 + zoom.lift * t;
        let endpoint = |d: f32, lift: f32| {
            self.icon(Rect::new(centre_x - d * 0.5, base_y - lift - d * 0.5, d, d))
        };
        let (a, _) = endpoint(zoom.rest, 0.);
        let (b, side) = endpoint(zoom.peak, zoom.lift);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        (
            Rect::new(mix(a.x, b.x), mix(a.y, b.y), mix(a.w, b.w), mix(a.h, b.h)),
            side,
        )
    }
}
struct CachedBitmap {
    // Keep the address unique without keeping the source alive after eviction.
    source: std::sync::Weak<[u8]>,
    bmp: ID2D1Bitmap,
    used: u64,
}
struct Paint {
    glass: bool,
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    fmt: HashMap<FontKey, IDWriteTextFormat>,
    images: HashMap<(usize, u32, bool), CachedBitmap>,
    sequence: u64,
}
pub struct Renderer {
    rt: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    paint: Paint,
    glass: Option<glass::Glass>,
    frame: frame::Frame,
    pub surface: Surface,
    bound: Option<RECT>,
}
impl Renderer {
    pub fn new(width: i32, height: i32, left: i32, top: i32, scale: f32) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let options = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: format(),
                dpiX: 96. * scale,
                dpiY: 96. * scale,
                ..Default::default()
            };
            let shared = if i64::from(width) * i64::from(height) >= 480_000 {
                Surface::shared(&factory, &options, width, height, left, top, scale).ok()
            } else {
                None
            };
            let (surface, rt) = if let Some(pair) = shared {
                pair
            } else {
                use windows::core::Interface;
                let surface = Surface::new(width, height, left, top, scale, None)?;
                let rt = factory.CreateDCRenderTarget(&options)?;
                rt.BindDC(
                    surface.dc,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: height,
                    },
                )?;
                (surface, rt.cast::<ID2D1RenderTarget>()?)
            };
            rt.SetDpi(96. * scale, 96. * scale);
            let brush = rt.CreateSolidColorBrush(&color(INK), None)?;
            Ok(Self {
                rt,
                brush,
                glass: None,
                frame: frame::Frame::default(),
                paint: Paint {
                    glass: false,
                    factory,
                    dw,
                    fmt: HashMap::new(),
                    images: HashMap::new(),
                    sequence: 0,
                },
                surface,
                bound: None,
            })
        }
    }
    pub fn glass_active(&self) -> bool {
        self.glass.is_some()
    }
    /// Returns true if previously rasterised content needs to be refreshed.
    pub fn set_glass(&mut self, amount: u8, accent: u32) -> bool {
        let amount = amount.min(3);
        let requested = (amount != 0).then_some((amount, accent));
        if self.glass.as_ref().map(|g| g.key) == requested {
            return false;
        }
        let active = self.glass.is_some();
        let next =
            requested.and_then(|(level, tint)| glass::Glass::new(&self.rt, level, tint).ok());
        self.paint.glass = next.is_some();
        self.glass = next;
        active || self.paint.glass
    }
    pub fn texture(&mut self, ui: Ui, pad: f32, editor: &mut Editor) -> Result<Layer> {
        self.texture_for(ui, pad, editor, None)
    }
    pub fn texture_for(
        &mut self,
        ui: Ui,
        pad: f32,
        editor: &mut Editor,
        place: Option<Place>,
    ) -> Result<Layer> {
        unsafe {
            let w = ui.width + 2. * pad;
            let h = ui.height + 2. * pad;
            let size = D2D_SIZE_F {
                width: w,
                height: h,
            };
            let scale = self.surface.dpi;
            let pix = if let Some(p) = place {
                D2D_SIZE_U {
                    width: (p.w * scale).round().max(1.) as u32,
                    height: (p.h * scale).round().max(1.) as u32,
                }
            } else {
                D2D_SIZE_U {
                    width: (w * scale).ceil() as u32,
                    height: (h * scale).ceil() as u32,
                }
            };
            let grid = PixelGrid {
                x: pix.width as f32 / w,
                y: pix.height as f32 / h,
                pad,
            };
            let rt = self.rt.CreateCompatibleRenderTarget(
                Some(&size),
                Some(&pix),
                Some(&format()),
                D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
            )?;
            let mut fields = HashMap::new();
            let ink = rt.CreateSolidColorBrush(&color(WHITE), None)?;
            rt.BeginDraw();
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.Clear(None);
            rt.SetTransform(&Matrix3x2::translation(pad, pad));
            let result = self.paint.record(&rt, &ink, &ui, editor, &mut fields, grid);
            rt.EndDraw(None, None)?;
            result?;
            let bmp = rt.GetBitmap()?;
            Ok(Layer {
                bmp,
                ui,
                pad,
                fields,
            })
        }
    }
    pub fn region(&self, areas: impl Iterator<Item = Place>) -> Option<RECT> {
        let mut r = RECT {
            left: self.surface.size.cx,
            top: self.surface.size.cy,
            right: 0,
            bottom: 0,
        };
        let s = self.surface.dpi;
        for p in areas.filter(|p| p.alpha > 0.001) {
            r.left = r.left.min(((p.x * s).floor() as i32 - 1).max(0));
            r.top = r.top.min(((p.rect().y * s).floor() as i32 - 1).max(0));
            r.right = r
                .right
                .max((((p.x + p.w) * s).ceil() as i32 + 1).min(self.surface.size.cx));
            r.bottom = r
                .bottom
                .max(((p.bottom * s).ceil() as i32 + 1).min(self.surface.size.cy));
        }
        (r.left < r.right && r.top < r.bottom).then_some(r)
    }
    #[cfg(test)]
    pub(crate) fn painted_fraction(&self) -> f64 {
        let w = self.surface.size.cx;
        let h = self.surface.size.cy;
        self.bound.map_or(1., |r| {
            f64::from(r.right - r.left) * f64::from(r.bottom - r.top)
                / (f64::from(w) * f64::from(h))
        })
    }
    pub fn set_clip(&mut self, dirty: Option<RECT>) {
        self.bound = dirty;
    }
    pub fn begin(&self) {
        self.frame.begin();
        unsafe {
            self.rt.BeginDraw();
            if let Some(c) = self.bound {
                let s = self.surface.dpi;
                let local = D2D_RECT_F {
                    left: c.left as f32 / s,
                    top: c.top as f32 / s,
                    right: c.right as f32 / s,
                    bottom: c.bottom as f32 / s,
                };
                self.rt
                    .PushAxisAlignedClip(&local, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            self.rt.Clear(None);
        }
    }
    pub fn bar_backdrop(
        &self,
        p: Place,
        hover: bool,
        islands: bool,
        paint: Option<crate::panel_color::Paint>,
    ) {
        self.frame.backdrop(p);
        self.strip_material(p, hover, islands, paint, p.h);
    }
    // A tall context menu is still painted like the resting strip. Its
    // height must not trigger the expanded-page opacity or colour morph.
    pub(crate) fn context_backdrop(&self, p: Place, style: crate::panel_color::MenuStyle) {
        self.strip_material(p, false, style.islands, style.paint, style.height);
    }
    fn strip_material(
        &self,
        p: Place,
        hover: bool,
        islands: bool,
        paint: Option<crate::panel_color::Paint>,
        height: f32,
    ) {
        let c = if hover { 0xff0f0f15 } else { INK };
        if let Some(tint) = paint {
            if p.alpha > 0.001 && p.w > 1. && p.h > 1. {
                self.custom_bar(p, tint, hover);
            }
            return;
        }
        self.material_backdrop(p, c, height);
        if !islands || p.alpha < 0.001 || height >= 132. || p.w <= 1. || p.h <= 1. {
            return;
        }
        let Some(material) = &self.glass else { return };
        // Keep the compact strip dark on bright wallpapers. Uncover the
        // glass progressively, even when a transition is reversed mid-frame.
        let t = ((132. - height) / 88.).clamp(0., 1.);
        let mut b = color(if hover { 0xff15131c } else { 0xff0c0910 });
        let strength = match material.key.0 {
            1 => 0.55,
            2 => 0.73,
            _ => 0.9,
        };
        b.a = p.alpha * strength * t * t * (3. - 2. * t);
        self.fill(p, b);
    }
    fn custom_bar(&self, p: Place, tint: crate::panel_color::Paint, hover: bool) {
        let alpha = p.alpha.clamp(0., 1.);
        let opacity = f32::from(100_u8.saturating_sub(tint.transparency)) / 100.;
        // The entire morph and the expanded menu share one source-over fill.
        // Leave the lowest clickable alpha even on the first opening frame.
        let mut ink = color(tint.rgb);
        ink.a = (alpha * opacity).max(1. / 255.);
        self.fill(p, ink);
        if let Some(glass) = &self.glass
            && p.r > 0.
        {
            glass.edges(&self.rt, p, self.surface.dpi, alpha * opacity, hover);
        }
    }
    fn fill(&self, p: Place, b: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&b);
            self.rt
                .FillRoundedRectangle(&rounded(p.rect(), p.r), &self.brush);
        }
    }
    pub fn backdrop(&self, p: Place, c: u32) {
        self.material_backdrop(p, c, p.h);
    }
    pub(crate) fn popup_backdrop(
        &self,
        p: Place,
        fallback: u32,
        tint: Option<crate::panel_color::Paint>,
    ) {
        if let Some(tint) = tint {
            if p.alpha > 0.001 && p.w > 1. && p.h > 1. {
                self.custom_bar(p, tint, false);
            }
        } else {
            self.backdrop(p, fallback);
        }
    }
    fn material_backdrop(&self, p: Place, c: u32, height: f32) {
        if p.alpha > 0.001 && p.w > 1. && p.h > 1. {
            if let Some(glass) = &self.glass
                && p.r > 0.
            {
                let mut ink = color(c);
                ink.a *= p.alpha * glass.depth(height, c);
                self.fill(p, ink);
                glass.edges(&self.rt, p, self.surface.dpi, p.alpha, c == 0xff0f0f15);
                return;
            }
            let mut b = color(c);
            b.a *= p.alpha;
            self.fill(p, b);
        }
    }
    pub fn composite(&self, bmp: &ID2D1Bitmap, p: Place, alpha: f32) -> Result<()> {
        if alpha * p.alpha < 0.002 || p.w <= 1. || p.h <= 1. {
            return Ok(());
        }
        self.frame.composite(bmp, p, alpha);
        unsafe { paint_bitmap(&self.rt, bmp, p.rect(), p.r, p.alpha * alpha, false) }
    }
    /// Import the application's off-screen test surface without a desktop capture.
    #[cfg(test)]
    pub(crate) fn guide_frame(&self, src: &Self) -> Result<ID2D1Bitmap> {
        let w = src.surface.size.cx as u32;
        let h = src.surface.size.cy as u32;
        let pixels = src.surface.pixels();
        assert_eq!(pixels.len(), w as usize * h as usize * 4);
        unsafe {
            self.rt.CreateBitmap(
                D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                Some(pixels.as_ptr().cast()),
                w * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: format(),
                    dpiX: 96.,
                    dpiY: 96.,
                },
            )
        }
    }

    pub fn freeze(&self, where_: Place) -> Option<ID2D1Bitmap> {
        self.frame.freeze(&self.rt, where_, self.surface.dpi)
    }
    // Keep the content at a uniform scale and reveal it through the animated outline.
    pub fn reveal(
        &self,
        bmp: &ID2D1Bitmap,
        p: Place,
        reference: Place,
        opacity: f32,
        zoom: f32,
    ) -> Result<()> {
        if opacity * p.alpha < 0.003 || p.w <= 1. || p.h <= 1. {
            return Ok(());
        }
        self.frame.remember(bmp, p, reference, opacity, zoom);
        paint_reveal(&self.rt, bmp, p, reference, opacity, zoom)
    }
    pub fn finish(&self) -> Result<()> {
        unsafe {
            if self.bound.is_some() {
                self.rt.PopAxisAlignedClip();
            }
            self.rt.EndDraw(None, None)?;
            // Flush deferred GDI copies before the DIB is inspected or submitted to DWM.
            let _ = GdiFlush();
        }
        Ok(())
    }
}
fn paint_reveal(
    rt: &ID2D1RenderTarget,
    bmp: &ID2D1Bitmap,
    p: Place,
    reference: Place,
    opacity: f32,
    zoom: f32,
) -> Result<()> {
    let w = reference.w * zoom;
    let h = reference.h * zoom;
    let dx = p.x + (p.w - w) * 0.5;
    let dy = p.bottom - h - (p.h - h).max(0.) * 0.16;
    unsafe {
        let size = bmp.GetSize();
        let tr = Matrix3x2 {
            M11: w / size.width,
            M12: 0.,
            M21: 0.,
            M22: h / size.height,
            M31: dx,
            M32: dy,
        };
        let props = D2D1_BRUSH_PROPERTIES {
            opacity: (opacity * p.alpha).clamp(0., 1.),
            transform: tr,
        };
        let options = D2D1_BITMAP_BRUSH_PROPERTIES {
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            ..Default::default()
        };
        let brush = rt.CreateBitmapBrush(bmp, Some(&options), Some(&props))?;
        rt.PushAxisAlignedClip(&rect(Rect::new(dx, dy, w, h)), D2D1_ANTIALIAS_MODE_ALIASED);
        rt.FillRoundedRectangle(&rounded(p.rect(), p.r), &brush);
        rt.PopAxisAlignedClip();
    }
    Ok(())
}
unsafe fn paint_bitmap(
    rt: &ID2D1RenderTarget,
    bmp: &ID2D1Bitmap,
    r: Rect,
    radius: f32,
    alpha: f32,
    cover: bool,
) -> Result<()> {
    if r.w <= 0. || r.h <= 0. {
        return Ok(());
    }
    let b = bmp.GetSize();
    let (mut sx, mut sy) = (r.w / b.width, r.h / b.height);
    if cover {
        sx = sx.max(sy);
        sy = sx;
    }
    let tr = Matrix3x2 {
        M11: sx,
        M12: 0.,
        M21: 0.,
        M22: sy,
        M31: r.x + (r.w - sx * b.width) * 0.5,
        M32: r.y + (r.h - sy * b.height) * 0.5,
    };
    let props = D2D1_BRUSH_PROPERTIES {
        opacity: alpha.clamp(0., 1.),
        transform: tr,
    };
    let options = D2D1_BITMAP_BRUSH_PROPERTIES {
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
        ..Default::default()
    };
    let brush = rt.CreateBitmapBrush(bmp, Some(&options), Some(&props))?;
    rt.FillRoundedRectangle(&rounded(r, radius), &brush);
    Ok(())
}
impl Paint {
    unsafe fn font(
        &mut self,
        size: f32,
        weight: u16,
        center: bool,
        icon: bool,
        multi: bool,
    ) -> Result<IDWriteTextFormat> {
        let key = (
            size.to_bits(),
            weight,
            center,
            icon,
            multi,
            crate::i18n::language(),
        );
        if let Some(fmt) = self.fmt.get(&key) {
            return Ok(fmt.clone());
        }
        let face = if icon {
            w!("Segoe Fluent Icons")
        } else {
            w!("Segoe UI Variable Text")
        };
        let fmt = self.dw.CreateTextFormat(
            face,
            None,
            DWRITE_FONT_WEIGHT(weight as i32),
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            crate::i18n::pick(w!("ru-RU"), w!("en-US"), w!("zh-CN")),
        )?;
        fmt.SetWordWrapping(if multi {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        })?;
        fmt.SetParagraphAlignment(if multi {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        })?;
        if center {
            fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        }
        if !icon && !multi {
            let dots = self.dw.CreateEllipsisTrimmingSign(&fmt)?;
            fmt.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &dots,
            )?;
        }
        self.fmt.insert(key, fmt.clone());
        Ok(fmt)
    }
    unsafe fn bitmap(
        &mut self,
        rt: &ID2D1RenderTarget,
        image: &Image,
        icon_size: u32,
        crop: bool,
    ) -> Result<ID2D1Bitmap> {
        let key = (image.bgra.as_ptr() as usize, icon_size, crop);
        self.sequence = self.sequence.wrapping_add(1);
        if let Some(cached) = self.images.get_mut(&key) {
            cached.used = self.sequence;
            return Ok(cached.bmp.clone());
        }
        let scaled;
        let src = if icon_size > 0 {
            scaled = if crop {
                crate::icon_scale::cover(image, icon_size)
            } else {
                crate::icon_scale::resize(image, icon_size)
            };
            &scaled
        } else {
            image
        };
        let b = rt.CreateBitmap(
            D2D_SIZE_U {
                width: src.w,
                height: src.h,
            },
            Some(src.bgra.as_ptr().cast()),
            src.w * 4,
            &D2D1_BITMAP_PROPERTIES {
                pixelFormat: format(),
                dpiX: 96.,
                dpiY: 96.,
            },
        )?;
        const LIMIT: usize = 256;
        if self.images.len() >= LIMIT {
            self.images
                .retain(|_, entry| entry.source.strong_count() > 0);
            if self.images.len() >= LIMIT
                && let Some((&oldest, _)) = self.images.iter().min_by_key(|(_, entry)| entry.used)
            {
                self.images.remove(&oldest);
            }
        }
        self.images.insert(
            key,
            CachedBitmap {
                source: Arc::downgrade(&image.bgra),
                bmp: b.clone(),
                used: self.sequence,
            },
        );
        Ok(b)
    }
    #[allow(clippy::too_many_arguments)]
    unsafe fn arc(
        &self,
        rt: &ID2D1RenderTarget,
        ink: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        r: f32,
        start: f32,
        deg: f32,
        thick: f32,
    ) -> Result<()> {
        if deg.abs() < 0.01 || r <= 0. || thick <= 0. {
            return Ok(());
        }
        let at = |a: f32| {
            let v = a.to_radians();
            point(x + r * v.cos(), y + r * v.sin())
        };
        let path = self.factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(at(start), D2D1_FIGURE_BEGIN_HOLLOW);
        let count = (deg.abs() / 120.).ceil().clamp(1., 8.) as i32;
        for i in 1..=count {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: at(start + deg * i as f32 / count as f32),
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.,
                sweepDirection: if deg >= 0. {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                },
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        rt.DrawGeometry(&path, ink, thick, None);
        for a in [start, start + deg] {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: at(a),
                    radiusX: thick / 2.,
                    radiusY: thick / 2.,
                },
                ink,
            );
        }
        Ok(())
    }
    unsafe fn record(
        &mut self,
        rt: &ID2D1RenderTarget,
        ink: &ID2D1SolidColorBrush,
        ui: &Ui,
        editor: &mut Editor,
        fields: &mut HashMap<String, FieldMap>,
        grid: PixelGrid,
    ) -> Result<()> {
        for (index, op) in ui.ops.iter().enumerate() {
            match op {
                Draw::Highlight(r, fallback, c) => {
                    if r.w > 0. && r.h > 0. {
                        let rad = ui.highlight_radius(index, *r, *fallback);
                        ink.SetColor(&color(*c));
                        rt.FillRoundedRectangle(&rounded(*r, rad), ink);
                    }
                }
                Draw::Box(r, rad, c) => {
                    if r.w > 0. && r.h > 0. {
                        if self.glass && glass::panel(rt, ink, *r, *rad, *c, grid) {
                            continue;
                        }
                        let c = if self.glass {
                            glass::background(ui, *r, grid.pad, *c)
                        } else {
                            *c
                        };
                        ink.SetColor(&color(c));
                        rt.FillRoundedRectangle(&rounded(*r, *rad), ink);
                    }
                }
                Draw::Text(r, s, size, c, weight, center, icon) => {
                    if s.is_empty() || r.w <= 0. || r.h <= 0. {
                        continue;
                    }
                    let f = self.font(*size, *weight, *center, *icon, false)?;
                    let str16: Vec<_> = s.encode_utf16().collect();
                    ink.SetColor(&color(if self.glass { glass::label(*c) } else { *c }));
                    rt.DrawText(
                        &str16,
                        &f,
                        &rect(*r),
                        ink,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                Draw::AppIcon(r, img, zoom) => {
                    if !(1..=512).contains(&img.w)
                        || !(1..=512).contains(&img.h)
                        || img.bgra.len() != (img.w * img.h * 4) as usize
                        || r.w <= 0.
                        || r.h <= 0.
                    {
                        continue;
                    }
                    let (at, side) = match zoom {
                        Some(range) => grid.zoom(*r, *range),
                        None => grid.icon(*r),
                    };
                    if let Ok(b) = self.bitmap(rt, img, side, false) {
                        let mode = if zoom.is_some() {
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                        } else {
                            D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                        };
                        rt.DrawBitmap(&b, Some(&rect(at)), 1., mode, None);
                    }
                }
                Draw::Underlay(r, img, amount) => {
                    if img.w > 0
                        && img.h > 0
                        && img.w <= 8192
                        && img.h <= 8192
                        && img.bgra.len() == (img.w * img.h * 4) as usize
                        && let Ok(b) = self.bitmap(rt, img, 0, false)
                    {
                        paint_bitmap(rt, &b, *r, if r.x < 0. { 0. } else { 18. }, *amount, true)?;
                    }
                }
                Draw::Art(r, rad, img, thumbnail) => {
                    if img.w == 0
                        || img.h == 0
                        || img.w > 8192
                        || img.h > 8192
                        || img.bgra.len() < (img.w * img.h * 4) as usize
                    {
                        continue;
                    }
                    // Prefilter only the compact tile, then paint it on the
                    // destination pixel grid with its original rounded clip.
                    let (at, side) = if *thumbnail { grid.icon(*r) } else { (*r, 0) };
                    if let Ok(b) = self.bitmap(rt, img, side, *thumbnail) {
                        paint_bitmap(rt, &b, at, *rad, 1., !*thumbnail)?;
                    }
                }
                Draw::Line(x, y, x2, y2, t, c) => {
                    ink.SetColor(&color(*c));
                    rt.DrawLine(point(*x, *y), point(*x2, *y2), ink, *t, None);
                }
                Draw::Arc(cx, cy, r, from, deg, stroke, c) => {
                    let track = if self.glass && *c == 0xff37373f {
                        // The arc and its round caps overlap. Keep the track
                        // opaque so the cap touches the stroke seamlessly.
                        0xff68758c
                    } else {
                        *c
                    };
                    ink.SetColor(&color(track));
                    self.arc(rt, ink, *cx, *cy, *r, *from, *deg, *stroke)?;
                }
                Draw::Gradient(r, rad, a, b) => {
                    let shade = |c| {
                        color(if self.glass {
                            glass::background(ui, *r, grid.pad, c)
                        } else {
                            c
                        })
                    };
                    let stops = rt.CreateGradientStopCollection(
                        &[
                            D2D1_GRADIENT_STOP {
                                position: 0.0,
                                color: shade(*a),
                            },
                            D2D1_GRADIENT_STOP {
                                position: 1.,
                                color: shade(*b),
                            },
                        ],
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    )?;
                    let brush = rt.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: point(r.x, r.y),
                            endPoint: point(r.x, r.y + r.h),
                        },
                        None,
                        &stops,
                    )?;
                    rt.FillRoundedRectangle(&rounded(*r, *rad), &brush);
                }

                Draw::Field(r, id, value, placeholder, multi, custom) => {
                    let colors = custom.unwrap_or(FieldInk {
                        text: WHITE,
                        placeholder: if self.glass { glass::label(GREY) } else { GREY },
                        caret: ui.accent,
                    });
                    let focus = id == &editor.focus;
                    let size = if *multi {
                        15.
                    } else if r.h >= 38. {
                        16.
                    } else {
                        13.6
                    };
                    let font = self.font(size, 400, false, false, *multi)?;
                    let actual: Vec<_> = value.encode_utf16().collect();
                    let layout = self.dw.CreateTextLayout(
                        &actual,
                        &font,
                        if *multi { r.w.max(1.) } else { 1_000_000. },
                        if *multi { 1_000_000. } else { r.h },
                    )?;
                    let (mut sx, mut sy) = (0., 0.);
                    let mut cursor = None;
                    if focus {
                        editor.fix(value);
                        let (x, y, h) = edit::position(&layout, edit::to_utf16(value, editor.head));
                        if !*multi {
                            editor.sx = editor.sx.clamp((x - r.w + 4.).max(0.), x.max(0.));
                            editor.sy = 0.;
                        } else {
                            editor.sx = 0.;
                            if editor.caret && editor.note_scroll.is_none() {
                                editor.sy = editor
                                    .sy
                                    .clamp((y + h + 2. - r.h).max(0.).min(y.max(0.)), y.max(0.));
                            }
                        }
                        sx = editor.sx;
                        sy = editor.sy;
                        if editor.caret || editor.base != editor.head {
                            cursor = Some((x, y, h));
                        }
                    }
                    if *multi && (focus || editor.note_scroll.is_some()) {
                        let mut metrics = DWRITE_TEXT_METRICS::default();
                        let _ = layout.GetMetrics(&mut metrics);
                        let limit = (metrics.height + 4. - r.h).max(0.);
                        sy = editor.note_scroll.unwrap_or(sy).clamp(0., limit);
                        if let Some(offset) = &mut editor.note_scroll {
                            *offset = sy;
                        }
                        if focus {
                            editor.sy = sy;
                        }
                    }
                    rt.PushAxisAlignedClip(&rect(*r), D2D1_ANTIALIAS_MODE_ALIASED);
                    if focus && editor.head != editor.base {
                        let (lo, hi) = editor.ordered();
                        let start = edit::to_utf16(value, lo);
                        let len = edit::to_utf16(value, hi) - start;
                        let mut count = 0u32;
                        let _ = layout.HitTestTextRange(
                            start,
                            len,
                            r.x - sx,
                            r.y - sy,
                            None,
                            &mut count,
                        );
                        let mut locations =
                            vec![DWRITE_HIT_TEST_METRICS::default(); (count as usize).min(60000)];
                        if layout
                            .HitTestTextRange(
                                start,
                                len,
                                r.x - sx,
                                r.y - sy,
                                Some(&mut locations),
                                &mut count,
                            )
                            .is_ok()
                        {
                            ink.SetColor(&color((colors.caret & 0xffffff) | 0x66000000));
                            for item in locations {
                                rt.FillRectangle(
                                    &rect(Rect::new(item.left, item.top, item.width, item.height)),
                                    ink,
                                );
                            }
                        }
                    }
                    if value.is_empty() {
                        ink.SetColor(&color(colors.placeholder));
                        let s: Vec<_> = placeholder.encode_utf16().collect();
                        rt.DrawText(
                            &s,
                            &font,
                            &rect(*r),
                            ink,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    } else {
                        ink.SetColor(&color(colors.text));
                        rt.DrawTextLayout(
                            point(r.x - sx, r.y - sy),
                            &layout,
                            ink,
                            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        );
                    }
                    if let Some((x, y, h)) = cursor {
                        let x = (r.x + x - sx).round() + 0.5;
                        ink.SetColor(&color(colors.caret));
                        rt.DrawLine(
                            point(x, r.y + y - sy + 1.),
                            point(x, r.y + y - sy + h - 1.),
                            ink,
                            1.3,
                            None,
                        );
                    }
                    rt.PopAxisAlignedClip();
                    fields.insert(
                        id.clone(),
                        FieldMap {
                            layout,
                            dx: sx,
                            dy: sy,
                            multi: *multi,
                        },
                    );
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod icon_tests {
    use super::*;
    #[test]
    fn far_end_of_translated_strip_keeps_a_single_pixel_anchor_at_three_hundred_percent() {
        let grid = PixelGrid {
            x: 3.,
            y: 3.,
            pad: 16.,
        };
        let zoom = IconZoom {
            rest: 19.,
            peak: 19. * 1.2,
            lift: 1.5,
        };
        let mut previous = f32::INFINITY;
        for i in 0..=48 {
            let t = i as f32 / 48.;
            let side = zoom.rest + (zoom.peak - zoom.rest) * t;
            let mut r = Rect::new(
                11.5 * 32. - side * 0.5,
                21.5 - zoom.lift * t - side * 0.5,
                side,
                side,
            );
            r.x += 159.;
            let (at, _) = grid.zoom(r, zoom);
            assert!(at.x <= previous);
            if i > 0 {
                assert!((previous - at.x) * grid.x < 0.2);
            }
            previous = at.x;
        }
    }

    #[test]
    fn endpoints_snap_once_and_each_step_moves_continuously() {
        for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
            for factor in [1., 0.87] {
                let grid = PixelGrid {
                    x: dpi * factor,
                    y: dpi * factor,
                    pad: 16.,
                };
                for (start, end, lift) in [(26., 29., 0.), (36., 39.75, 0.), (29., 34.8, 1.5)] {
                    let zoom = IconZoom {
                        rest: start,
                        peak: end,
                        lift,
                    };
                    let rect = |side, t| {
                        Rect::new(142.5 - side / 2., 21.5 - t * lift - side / 2., side, side)
                    };
                    let mut prior = None::<Rect>;
                    let mut key = None;
                    for k in 0..=48 {
                        let t = k as f32 / 48.;
                        let size = start + (end - start) * t;
                        let (at, pixels) = grid.zoom(rect(size, t), zoom);
                        assert_eq!(*key.get_or_insert(pixels), pixels);
                        if k == 0 || k == 48 {
                            assert_eq!(at, grid.icon(rect(size, t)).0);
                            for (v, s) in [
                                (at.x + grid.pad, grid.x),
                                (at.y + grid.pad, grid.y),
                                (at.w, grid.x),
                                (at.h, grid.y),
                            ] {
                                assert!((v * s - (v * s).round()).abs() < 0.0001)
                            }
                        }
                        if let Some(last) = prior {
                            assert!(at.w >= last.w && at.x <= last.x && at.y <= last.y);
                            assert!((last.x - at.x) * grid.x <= 0.51);
                            assert!((last.y - at.y) * grid.y <= 0.51);
                        }
                        prior = Some(at)
                    }
                }
            }
        }
    }
}

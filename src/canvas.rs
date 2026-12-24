//! Software Direct2D + DirectWrite canvas over a 32-bit DIB. One unit is one physical pixel.

use crate::{
    geometry::Area,
    image::{blit, Image},
};
use windows::{
    core::*,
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
};
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

impl From<Area> for Rect {
    fn from(a: Area) -> Self {
        Self::new(a.x as f32, a.y as f32, a.w as f32, a.h as f32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub f32, pub f32, pub f32, pub f32);

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a)
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self(self.0, self.1, self.2, a)
    }

    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

pub struct Canvas {
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    write: IDWriteFactory,
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut canvas = Self {
                target,
                brush,
                write,
                dc: CreateCompatibleDC(None),
                bitmap: HBITMAP::default(),
                bits: std::ptr::null_mut(),
                w: 0,
                h: 0,
            };
            canvas.resize(w, h)?;
            Ok(canvas)
        }
    }

    pub fn resize(&mut self, w: i32, h: i32) -> Result<()> {
        if (self.w, self.h) == (w, h) {
            return Ok(());
        }
        unsafe {
            let (b, bits) = create_dib(w, h)?;
            SelectObject(self.dc, b.into());
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(self.bitmap.into());
            }
            self.bitmap = b;
            self.bits = bits;
        }
        (self.w, self.h) = (w, h);
        Ok(())
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    /// Raw pixels. Only valid outside `begin` / `end`.
    pub fn pixels(&mut self) -> &mut [u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.w as usize * self.h as usize * 4)
        }
    }

    pub fn blit(&mut self, src: &Image, part: Area, at: (i32, i32)) {
        let (w, h) = (self.w, self.h);
        blit(self.pixels(), w, h, src, part, at);
    }

    pub fn to_image(&mut self) -> Image {
        let (w, h) = (self.w, self.h);
        Image { w, h, bgra: self.pixels().to_vec() }
    }

    /// Starts Direct2D drawing on top of the pixels that are already there.
    pub fn begin(&self) -> Result<()> {
        unsafe {
            self.target.BindDC(self.dc, &RECT { left: 0, top: 0, right: self.w, bottom: self.h })?;
            self.target.BeginDraw();
        }
        Ok(())
    }

    pub fn end(&self) -> Result<()> {
        unsafe { self.target.EndDraw(None, None) }
    }

    /// Shows the canvas in a layered window.
    pub fn present(&self, hwnd: HWND, at: POINT, opacity: u8) -> Result<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&at),
                Some(&SIZE { cx: self.w, cy: self.h }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }

    pub fn font(&self, family: PCWSTR, size: f32, bold: bool) -> Result<IDWriteTextFormat> {
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            let f = self.write.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-US"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(f)
        }
    }

    pub fn push_clip(&self, r: Rect) {
        unsafe { self.target.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn pop_clip(&self) {
        unsafe { self.target.PopAxisAlignedClip() }
    }

    fn ink(&self, color: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color.d2d()) };
        &self.brush
    }

    pub fn fill_rect(&self, r: Rect, color: Color) {
        unsafe { self.target.FillRectangle(&r.d2d(), self.ink(color)) }
    }

    pub fn fill_round(&self, r: Rect, radius: f32, color: Color) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.FillRoundedRectangle(&rr, self.ink(color)) }
    }

    pub fn stroke_round(&self, r: Rect, radius: f32, width: f32, color: Color) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawRoundedRectangle(&rr, self.ink(color), width, None) }
    }

    pub fn fill_circle(&self, x: f32, y: f32, radius: f32, color: Color) {
        self.fill_round(Rect::new(x - radius, y - radius, radius * 2.0, radius * 2.0), radius, color);
    }

    pub fn polygon(&self, points: &[(f32, f32)], color: Color) -> Result<()> {
        let Some((first, rest)) = points.split_first() else { return Ok(()) };
        let rest: Vec<Vector2> = rest.iter().map(|p| Vector2 { X: p.0, Y: p.1 }).collect();
        unsafe {
            let path = self.target.GetFactory()?.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(Vector2 { X: first.0, Y: first.1 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&rest);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.target.FillGeometry(&path, self.ink(color), None);
        }
        Ok(())
    }

    pub fn text(&self, text: &str, format: &IDWriteTextFormat, r: Rect, color: Color) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.target.DrawText(
                &wide,
                format,
                &r.d2d(),
                self.ink(color),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    pub fn text_centered(&self, text: &str, format: &IDWriteTextFormat, r: Rect, color: Color) {
        unsafe {
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        self.text(text, format, r, color);
    }

    /// Draws an opaque image stretched over `to`, smoothly or with hard pixel edges.
    pub fn draw_image(&self, img: &Image, to: Rect, smooth: bool) -> Result<()> {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let mode = if smooth {
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
        } else {
            D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
        };
        unsafe {
            let bmp = self.target.CreateBitmap(
                D2D_SIZE_U { width: img.w as u32, height: img.h as u32 },
                Some(img.bgra.as_ptr() as *const _),
                img.w as u32 * 4,
                &props,
            )?;
            self.target.DrawBitmap(&bmp, Some(&to.d2d()), 1.0, mode, None);
        }
        Ok(())
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(self.bitmap.into());
            }
        }
    }
}

/// Creates a top-down 32-bit DIB and returns it with its pixel pointer.
pub fn create_dib(w: i32, h: i32) -> Result<(HBITMAP, *mut u8)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bmp = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)? };
    Ok((bmp, bits as *mut u8))
}

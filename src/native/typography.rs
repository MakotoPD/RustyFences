//! DirectWrite text drawn into a transparent software surface for the layered fences.

use super::system::wide;
use rustyfences::layout::Bounds;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{DRAW_TEXT_FORMAT, DT_CENTER, DT_RIGHT};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{PCWSTR, w};

#[derive(Clone)]
struct Surface {
    bitmap: IWICBitmap,
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    width: u32,
    height: u32,
}

#[derive(Eq, Hash, PartialEq)]
struct Font {
    family: String,
    size: u32,
    bold: bool,
    alignment: u32,
    multiline: bool,
}

struct Resources {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    formats: HashMap<Font, IDWriteTextFormat>,
    widths: HashMap<(String, u32, String), u32>,
    surface: Option<Surface>,
}

thread_local! {
    static RESOURCES: RefCell<Option<Resources>> = const { RefCell::new(None) };
}

impl Resources {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: Fence painting runs on the OLE-initialized UI thread. The factories are
        // retained in thread-local state and are never passed to another thread.
        unsafe {
            Ok(Self {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                formats: HashMap::new(),
                widths: HashMap::new(),
                surface: None,
            })
        }
    }

    fn surface(&mut self, width: u32, height: u32) -> windows::core::Result<Surface> {
        if let Some(surface) = &self.surface
            && surface.width >= width
            && surface.height >= height
        {
            return Ok(surface.clone());
        }
        let (width, height) = self.surface.as_ref().map_or((width, height), |surface| {
            (width.max(surface.width), height.max(surface.height))
        });
        let (width, height) = (width.next_multiple_of(64), height.next_multiple_of(64));
        // SAFETY: WIC allocates the specified premultiplied pixel buffer. Direct2D owns a
        // reference to that same bitmap for the lifetime of the software render target.
        let surface = unsafe {
            let bitmap = self.wic.CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let target = self.d2d.CreateWicBitmapRenderTarget(
                &bitmap,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.,
                    dpiY: 96.,
                    ..Default::default()
                },
            )?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&rgba([255; 3], 255), None)?;
            Surface {
                bitmap,
                target,
                brush,
                width,
                height,
            }
        };
        self.surface = Some(surface.clone());
        Ok(surface)
    }

    fn format(&mut self, font: Font) -> windows::core::Result<IDWriteTextFormat> {
        if let Some(format) = self.formats.get(&font) {
            return Ok(format.clone());
        }
        let family = wide(&font.family);
        let align = match DRAW_TEXT_FORMAT(font.alignment) {
            DT_CENTER => DWRITE_TEXT_ALIGNMENT_CENTER,
            DT_RIGHT => DWRITE_TEXT_ALIGNMENT_TRAILING,
            _ => DWRITE_TEXT_ALIGNMENT_LEADING,
        };
        // SAFETY: The face and locale strings are null-terminated, and DirectWrite
        // copies the format settings before returning the owned COM object.
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                if font.bold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font.size as f32,
                w!(""),
            )?;
            format.SetTextAlignment(align)?;
            format.SetParagraphAlignment(if font.multiline {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            })?;
            format.SetWordWrapping(if font.multiline {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &ellipsis,
            )?;
            format
        };
        if self.formats.len() >= 48 {
            self.formats.clear();
        }
        self.formats.insert(font, format.clone());
        Ok(format)
    }
}

pub(super) fn text_width(family: &str, size: u32, text: &str) -> Option<u32> {
    RESOURCES.with_borrow_mut(|state| {
        if state.is_none() {
            *state = Resources::new().ok();
        }
        let state = state.as_mut()?;
        let key = (family.to_owned(), size, text.to_owned());
        if let Some(&width) = state.widths.get(&key) {
            return Some(width);
        }
        let format = state
            .format(Font {
                family: family.into(),
                size,
                bold: false,
                alignment: 0,
                multiline: false,
            })
            .ok()?;
        let text: Vec<_> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: DirectWrite receives the complete UTF-16 slice, a live format and a
        // writable metrics structure. The unconstrained layout is used only for measure.
        unsafe {
            state
                .dwrite
                .CreateTextLayout(&text, &format, 16_384., 64.)
                .ok()?
                .GetMetrics(&mut metrics)
                .ok()?;
        }
        let width = metrics.widthIncludingTrailingWhitespace.ceil() as u32 + 1;
        if state.widths.len() >= 256 {
            state.widths.clear();
        }
        state.widths.insert(key, width);
        Some(width)
    })
}

fn rect(area: Bounds) -> D2D_RECT_F {
    D2D_RECT_F {
        left: area.x as f32,
        top: area.y as f32,
        right: area.right() as f32,
        bottom: area.bottom() as f32,
    }
}

fn rgba([r, g, b]: [u8; 3], opacity: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(r) / 255.,
        g: f32::from(g) / 255.,
        b: f32::from(b) / 255.,
        a: f32::from(opacity) / 255.,
    }
}

pub(super) struct Canvas {
    surface: Surface,
    area: Bounds,
}

pub(super) struct Label<'a> {
    pub area: Bounds,
    pub text: &'a str,
    pub family: &'a str,
    pub size: u32,
    pub color: [u8; 3],
    pub opacity: u8,
    pub bold: bool,
    pub align: DRAW_TEXT_FORMAT,
    pub multiline: bool,
    pub clip: Option<Bounds>,
    pub rotated: bool,
}

impl Canvas {
    pub fn begin(area: Bounds) -> Option<Self> {
        if area.width == 0 || area.height == 0 {
            return None;
        }
        let surface = RESOURCES.with_borrow_mut(|state| {
            if state.is_none() {
                *state = Resources::new().ok();
            }
            state.as_mut()?.surface(area.width, area.height).ok()
        })?;
        // SAFETY: This canvas owns the drawing interval on the UI thread, bounded by
        // finish(). The clip restricts the clear to the current frame on a reused bitmap.
        unsafe {
            surface.target.BeginDraw();
            surface
                .target
                .PushAxisAlignedClip(&rect(area), D2D1_ANTIALIAS_MODE_ALIASED);
            surface.target.Clear(Some(&rgba([0; 3], 0)));
        }
        Some(Self { surface, area })
    }

    pub fn draw(&self, label: Label<'_>) -> bool {
        let Some(format) = RESOURCES.with_borrow_mut(|state| {
            state
                .as_mut()?
                .format(Font {
                    family: label.family.to_owned(),
                    size: label.size,
                    bold: label.bold,
                    alignment: label.align.0,
                    multiline: label.multiline,
                })
                .ok()
        }) else {
            return false;
        };
        let text: Vec<_> = label.text.encode_utf16().collect();
        let target = &self.surface.target;
        let brush = &self.surface.brush;
        // SAFETY: Text and rectangles live through the synchronous draw call. Clips
        // and the optional rotation are balanced before any subsequent text is drawn.
        unsafe {
            if let Some(clip) = label.clip {
                target.PushAxisAlignedClip(&rect(clip), D2D1_ANTIALIAS_MODE_ALIASED);
            }
            let previous = label.rotated.then(|| {
                let mut previous = Default::default();
                target.GetTransform(&mut previous);
                let mut rotation = previous;
                rotation.M11 = 0.;
                rotation.M12 = 1.;
                rotation.M21 = -1.;
                rotation.M22 = 0.;
                rotation.M31 = self.area.width as f32;
                rotation.M32 = 0.;
                target.SetTransform(&rotation);
                previous
            });
            brush.SetColor(&rgba(label.color, label.opacity));
            target.DrawText(
                &text,
                &format,
                &rect(label.area),
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            if let Some(previous) = previous {
                target.SetTransform(&previous);
            }
            if label.clip.is_some() {
                target.PopAxisAlignedClip();
            }
        }
        true
    }

    pub fn finish(self) -> Option<Pixels> {
        let width = self.area.width as usize;
        let height = self.area.height as usize;
        // SAFETY: Complete Direct2D drawing before locking the WIC bitmap. The lock
        // keeps the rectangle's byte buffer live until the compositor drops it.
        unsafe {
            self.surface.target.PopAxisAlignedClip();
            if self.surface.target.EndDraw(None, None).is_err() {
                RESOURCES.with_borrow_mut(|state| {
                    if let Some(state) = state {
                        state.surface = None;
                    }
                });
                return None;
            }
            let lock = self
                .surface
                .bitmap
                .Lock(
                    &WICRect {
                        X: 0,
                        Y: 0,
                        Width: width as i32,
                        Height: height as i32,
                    },
                    WICBitmapLockRead.0 as u32,
                )
                .ok()?;
            let stride = lock.GetStride().ok()? as usize;
            let mut size = 0;
            let mut bytes = std::ptr::null_mut();
            lock.GetDataPointer(&mut size, &mut bytes).ok()?;
            if bytes.is_null()
                || stride < width * 4
                || (size as usize) < (height - 1) * stride + width * 4
            {
                return None;
            }
            Some(Pixels {
                _lock: lock,
                bytes,
                stride,
                width,
                height,
            })
        }
    }
}

pub(super) fn clear() {
    RESOURCES.with_borrow_mut(|state| *state = None);
}

pub(super) struct Pixels {
    _lock: IWICBitmapLock,
    bytes: *const u8,
    stride: usize,
    width: usize,
    height: usize,
}

impl Pixels {
    pub fn row(&self, y: usize) -> &[[u8; 4]] {
        assert!(y < self.height);
        // SAFETY: finish checked the byte range and stride. Four-byte arrays only
        // require byte alignment and the WIC read lock outlives the returned slice.
        unsafe { std::slice::from_raw_parts(self.bytes.add(y * self.stride).cast(), self.width) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::OleInitialize;

    #[test]
    fn text_has_grayscale_coverage_and_keeps_transparent_pixels_clear() {
        // SAFETY: This test creates and releases its WIC resources on the same thread.
        unsafe { OleInitialize(None).unwrap() };
        let _ole = super::super::Ole;
        let area = Bounds {
            x: 0,
            y: 0,
            width: 180,
            height: 54,
        };
        let canvas = Canvas::begin(area).expect("a native text surface");
        assert!(canvas.draw(Label {
            area: Bounds {
                x: 4,
                y: 3,
                width: 160,
                height: 29
            },
            text: "Art  ·  Zażółć",
            family: "Segoe UI",
            size: 15,
            color: [255; 3],
            opacity: 255,
            bold: false,
            align: DT_CENTER,
            multiline: false,
            clip: None,
            rotated: false,
        }));
        let pixels = canvas.finish().expect("a readable text surface");
        let mut partial = false;
        let mut opaque = false;
        for y in 0..area.height as usize {
            for &[b, g, r, a] in pixels.row(y) {
                assert_eq!((b, g, r), (a, a, a));
                partial |= (1..255).contains(&a);
                opaque |= a == 255;
                if !(3..32).contains(&y) {
                    assert_eq!(a, 0);
                }
            }
        }
        assert!(
            partial && opaque,
            "glyphs have both solid strokes and antialiased edges"
        );
        assert!(
            text_width("Segoe UI", 15, "WWW").unwrap() > text_width("Segoe UI", 15, "iii").unwrap()
        );
        drop(pixels);
        clear();
    }
}

use super::{system, view, window};
use rustyfences::layout::{Bounds, Material};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Backdrop {
    foreground: HWND,
    surface: HWND,
    material: Material,
}

impl Backdrop {
    pub fn new(
        foreground: HWND,
        area: Bounds,
        material: Material,
        dark: bool,
        dpi: u32,
    ) -> Option<Self> {
        if material == Material::Solid {
            return None;
        }
        let liquid = material == Material::LiquidGlass;
        let surface = if liquid {
            window::composition_surface(area)
        } else {
            window::glass_surface(area)
        }
        .ok()?;
        let enabled = if liquid {
            rf_glass::attach_with(surface.0 as isize, options(dark, dpi))
        } else {
            system::backdrop(surface, material, dark)
        };
        if !enabled {
            window::destroy(surface, false);
            return None;
        }
        if liquid {
            rf_glass::exclude_from_capture(foreground.0 as isize, true);
        }
        // SAFETY: Both windows belong to the UI thread. Show the companion behind the already
        // painted foreground so its first composition frame cannot cover the title.
        unsafe {
            let _ = SetWindowPos(
                surface,
                Some(foreground),
                0,
                0,
                0,
                0,
                SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            );
        }
        if liquid {
            rf_glass::shown(surface.0 as isize);
        }
        Some(Self {
            foreground,
            surface,
            material,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.surface
    }

    pub fn update(&self, dark: bool, dpi: u32) {
        if self.liquid() {
            rf_glass::set_options(self.surface.0 as isize, options(dark, dpi));
        } else {
            system::backdrop(self.surface, self.material, dark);
        }
    }

    pub fn liquid(&self) -> bool {
        self.material == Material::LiquidGlass
    }

    pub fn ready(&self) -> bool {
        !self.liquid() || rf_glass::state(self.surface.0 as isize) == rf_glass::GlassState::Running
    }

    pub fn failed(&self) -> bool {
        if self.liquid()
            && let rf_glass::GlassState::Failed(reason) = rf_glass::state(self.surface.0 as isize)
        {
            eprintln!("RustyFences: Liquid Glass uses Acrylic on this window: {reason}");
            true
        } else {
            false
        }
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        if self.liquid() {
            rf_glass::exclude_from_capture(self.foreground.0 as isize, false);
            rf_glass::detach(self.surface.0 as isize);
        }
        window::destroy(self.surface, false);
    }
}

fn options(dark: bool, dpi: u32) -> rf_glass::GlassOptions {
    rf_glass::GlassOptions {
        radius_px: Some(system::px(10, dpi) as f32),
        cut_corners: true,
        ..rf_glass::GlassOptions::window(dark)
    }
}

struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    size: SIZE,
}

thread_local! {
    static BITMAPS: RefCell<HashMap<isize, Bitmap>> = RefCell::new(HashMap::new());
}

pub fn discard_bitmap(hwnd: HWND) {
    BITMAPS.with_borrow_mut(|bitmaps| {
        bitmaps.remove(&(hwnd.0 as isize));
    });
}

#[cfg(test)]
pub fn has_frame(hwnd: HWND) -> bool {
    BITMAPS.with_borrow(|bitmaps| bitmaps.contains_key(&(hwnd.0 as isize)))
}

impl Bitmap {
    fn new(width: i32, height: i32) -> windows::core::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: The bitmap info describes a top-down 32-bit DIB and the writable out pointer
        // receives the DIB allocation. The DC and GDI object remain owned until Drop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(windows::core::Error::from_thread());
            }
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(bitmap) => bitmap,
                Err(error) => {
                    let _ = DeleteDC(dc);
                    return Err(error);
                }
            };
            let previous = SelectObject(dc, bitmap.into());
            if previous.is_invalid() || bits.is_null() {
                let error = windows::core::Error::from_thread();
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bitmap.into());
                return Err(error);
            }
            Ok(Self {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                size: SIZE {
                    cx: width,
                    cy: height,
                },
            })
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: Restore the previously selected object before releasing this bitmap and DC.
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub fn paint(hwnd: HWND, area: Bounds, scene: &view::Scene) -> windows::core::Result<()> {
    if area.width == 0 || area.height == 0 {
        return Ok(());
    }
    let size = SIZE {
        cx: area.width as i32,
        cy: area.height as i32,
    };
    let handle = hwnd.0 as isize;
    let previous = BITMAPS.with_borrow_mut(|bitmaps| bitmaps.remove(&handle));
    let bitmap = match previous {
        Some(bitmap) if bitmap.size.cx == size.cx && bitmap.size.cy == size.cy => bitmap,
        _ => Bitmap::new(size.cx, size.cy)?,
    };
    view::paint_fence(bitmap.dc, area, scene);
    let wash = premultiplied(
        scene.style.color.unwrap_or_else(|| scene.look.surface()),
        if scene.glass {
            scene.look.glass_alpha()
        } else {
            1
        },
    );
    let [r, g, b] = view::GLASS_KEY;
    let key = u32::from_le_bytes([b, g, r, 0]);
    let width = area.width as usize;
    let height = area.height as usize;
    let radius = (system::px(10, scene.dpi) as usize)
        .min(width / 2)
        .min(height / 2);
    // SAFETY: Flush GDI before borrowing its DIB pixels. The selected bitmap owns width*height
    // contiguous u32 pixels, and UpdateLayeredWindow copies the live buffer synchronously.
    let result = unsafe {
        let _ = GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(bitmap.bits, width * height);
        let title = scene.title_color();
        let ink = scene.title_ink();
        let accent = premultiplied(scene.accent(), 255);
        let alpha = ((u16::from(scene.title_opacity) * 255 + 50) / 100).max(1) as u8;
        let vertical = scene.vertical_title();
        let heading = system::px(view::HEADER, scene.dpi) as usize;
        let rail = system::px(3, scene.dpi) as usize;
        for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
            let dy = radius.saturating_sub(y.min(height - 1 - y));
            let is_title = vertical || y < heading;
            for (x, pixel) in row.iter_mut().enumerate() {
                let dx = radius.saturating_sub(x.min(width - 1 - x));
                *pixel = if dx * dx + dy * dy > radius * radius {
                    0
                } else if is_title && !vertical && x < rail {
                    accent
                } else if is_title {
                    title_pixel(title, ink, alpha, *pixel as u8)
                } else if *pixel & 0x00ff_ffff == key {
                    wash
                } else {
                    *pixel | 0xff00_0000
                };
            }
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            BlendFlags: 0,
        };
        UpdateLayeredWindow(
            hwnd,
            None,
            None,
            Some(&size),
            Some(bitmap.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    };
    if result.is_ok() {
        BITMAPS.with_borrow_mut(|bitmaps| {
            bitmaps.insert(handle, bitmap);
        });
    }
    result
}

fn premultiplied([r, g, b]: [u8; 3], alpha: u8) -> u32 {
    let channel = |value| (u16::from(value) * u16::from(alpha) / 255) as u8;
    u32::from_le_bytes([channel(b), channel(g), channel(r), alpha])
}

fn title_pixel([r, g, b]: [u8; 3], ink: [u8; 3], background_alpha: u8, mask: u8) -> u32 {
    if mask == 0 {
        return premultiplied([r, g, b], background_alpha);
    }
    let coverage = u32::from(mask);
    let background = u32::from(background_alpha) * (255 - coverage) / 255;
    let channel =
        |bg: u8, fg: u8| ((u32::from(bg) * background + u32::from(fg) * coverage) / 255) as u8;
    u32::from_le_bytes([
        channel(b, ink[2]),
        channel(g, ink[1]),
        channel(r, ink[0]),
        (background + coverage) as u8,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_background_opacity_does_not_change_opaque_text() {
        let color = [120, 70, 40];
        let ink = [250, 245, 240];
        assert_eq!(
            title_pixel(color, ink, 64, 0).to_le_bytes(),
            [10, 17, 30, 64]
        );
        assert_eq!(
            title_pixel(color, ink, 64, 255).to_le_bytes(),
            [240, 245, 250, 255]
        );
        assert_eq!(
            title_pixel(color, ink, 255, 0).to_le_bytes(),
            [40, 70, 120, 255]
        );
    }
}

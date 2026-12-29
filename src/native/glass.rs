use super::{system, typography, view, window};
use rustyfences::layout::{Bounds, Material};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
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
    presented: SIZE,
    scene: Weak<view::Scene>,
    scroll: view::ScrollFrame,
    title_reveal: u8,
    pill_shift: Option<view::PillShift>,
    selection_revision: u64,
    label_mask: Option<Box<Bitmap>>,
}

thread_local! {
    static BITMAPS: RefCell<HashMap<isize, Bitmap>> = RefCell::new(HashMap::new());
}

pub fn discard_bitmap(hwnd: HWND) {
    BITMAPS.with_borrow_mut(|bitmaps| {
        bitmaps.remove(&(hwnd.0 as isize));
    });
}

pub fn invalidate_frame(hwnd: HWND) {
    BITMAPS.with_borrow_mut(|bitmaps| {
        if let Some(bitmap) = bitmaps.get_mut(&(hwnd.0 as isize)) {
            // Thumbnails can change the pixels while the scene itself stays the same.
            bitmap.scene = Weak::new();
        }
    });
}

#[cfg(test)]
pub fn has_frame(hwnd: HWND) -> bool {
    BITMAPS.with_borrow(|bitmaps| bitmaps.contains_key(&(hwnd.0 as isize)))
}

#[cfg(test)]
pub fn frame_scroll(hwnd: HWND) -> view::ScrollFrame {
    BITMAPS.with_borrow(|bitmaps| bitmaps[&(hwnd.0 as isize)].scroll)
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
                presented: SIZE::default(),
                scene: Weak::new(),
                scroll: view::ScrollFrame::default(),
                title_reveal: 0,
                pill_shift: None,
                selection_revision: 0,
                label_mask: None,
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

pub fn paint(hwnd: HWND, area: Bounds, scene: &Rc<view::Scene>) -> windows::core::Result<()> {
    if area.width == 0 || area.height == 0 {
        return Ok(());
    }
    let size = SIZE {
        cx: area.width as i32,
        cy: area.height as i32,
    };
    // A dock animation uses one expanded frame. Reveal it by changing the displayed crop
    // instead of rerasterizing text, icons and every alpha pixel at each animation step.
    let canvas = if scene.compact.is_none() {
        scene.full.map_or(area, |full| Bounds {
            width: full.width.max(area.width),
            height: full.height.max(area.height),
            ..area
        })
    } else {
        area
    };
    let handle = hwnd.0 as isize;
    let previous = BITMAPS.with_borrow_mut(|bitmaps| bitmaps.remove(&handle));
    let mut bitmap = match previous {
        Some(bitmap)
            if bitmap.size.cx == canvas.width as i32 && bitmap.size.cy == canvas.height as i32 =>
        {
            bitmap
        }
        _ => Bitmap::new(canvas.width as i32, canvas.height as i32)?,
    };
    let scroll = scene.scroll.get();
    let title_reveal = scene.title_reveal.get();
    let pill_shift = scene.pill_shift.get();
    let selection_revision = scene.selection.borrow().revision;
    let redraw = bitmap.scroll != scroll
        || bitmap.title_reveal != title_reveal
        || bitmap.pill_shift != pill_shift
        || bitmap.selection_revision != selection_revision
        || bitmap
            .scene
            .upgrade()
            .is_none_or(|last| !Rc::ptr_eq(&last, scene));
    if redraw {
        if scene.backdrop && scene.compact.is_none() && bitmap.label_mask.is_none() {
            bitmap.label_mask = Some(Box::new(Bitmap::new(
                canvas.width as i32,
                canvas.height as i32,
            )?));
        }
        render(&bitmap, canvas, scene);
        bitmap.scene = Rc::downgrade(scene);
        bitmap.scroll = scroll;
        bitmap.title_reveal = title_reveal;
        bitmap.pill_shift = pill_shift;
        bitmap.selection_revision = selection_revision;
    }
    let result = if redraw || bitmap.presented.cx != size.cx || bitmap.presented.cy != size.cy {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            BlendFlags: 0,
        };
        // SAFETY: UpdateLayeredWindow copies the live DIB buffer synchronously and the crop
        // is no larger than the backing bitmap.
        unsafe {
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
        }
    } else {
        Ok(())
    };
    if result.is_ok() {
        bitmap.presented = size;
        BITMAPS.with_borrow_mut(|bitmaps| {
            bitmaps.insert(handle, bitmap);
        });
    }
    result
}

fn render(bitmap: &Bitmap, area: Bounds, scene: &view::Scene) {
    let mask = bitmap
        .label_mask
        .as_deref()
        .filter(|_| scene.backdrop && scene.compact.is_none());
    if let Some(mask) = mask {
        view::fill(mask.dc, area, [0; 3]);
    }
    let canvas = typography::Canvas::begin(area);
    let used_canvas = canvas.is_some();
    let mut images = view::paint_fence(
        bitmap.dc,
        mask.map(|mask| mask.dc),
        canvas.as_ref(),
        area,
        scene,
    );
    let text = canvas.and_then(typography::Canvas::finish);
    if used_canvas && text.is_none() {
        if let Some(mask) = mask {
            view::fill(mask.dc, area, [0; 3]);
        }
        images = view::paint_fence(bitmap.dc, mask.map(|mask| mask.dc), None, area, scene);
    }
    let wash_color = scene.style.color.unwrap_or_else(|| scene.look.surface());
    let wash_alpha = if scene.glass {
        scene.look.glass_alpha()
    } else {
        1
    };
    let wash = premultiplied(wash_color, wash_alpha);
    let [r, g, b] = view::GLASS_KEY;
    let key = u32::from_le_bytes([b, g, r, 0]);
    let width = area.width as usize;
    let height = area.height as usize;
    let radius = (system::px(10, scene.dpi) as usize)
        .min(width / 2)
        .min(height / 2);
    // SAFETY: Flush GDI before borrowing its DIB pixels. The selected bitmap owns width*height
    // contiguous u32 pixels.
    unsafe {
        let _ = GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(bitmap.bits, width * height);
        let label_mask = mask.map(|mask| std::slice::from_raw_parts(mask.bits, width * height));
        let (title, alpha) = if scene.backdrop {
            (wash_color, wash_alpha)
        } else {
            (scene.title_color(), 255)
        };
        let ink = scene.title_ink();
        let label_ink = if scene.paths.is_empty() || scene.note.is_some() {
            scene.look.muted()
        } else {
            scene.look.text()
        };
        let vertical = scene.vertical_title();
        let heading = system::px(view::HEADER, scene.dpi) as usize;
        let pill = scene.active_pill(area.width);
        let highlight = scene.title_highlight(area.width, area.height);
        let pill_strength = if scene.look.dark() { 43. } else { 148. };
        let hover_strength =
            (if scene.look.dark() { 62. } else { 190. }) * f32::from(scene.title_opacity) / 100.
                * f32::from(scene.highlight_strength())
                / 255.;
        let hover_radius = system::px(8, scene.dpi) as f32;
        let title_base = premultiplied(title, alpha);
        for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
            let dy = radius.saturating_sub(y.min(height - 1 - y));
            let is_title = vertical || y < heading;
            let text = text.as_ref().map(|pixels| pixels.row(y));
            for (x, pixel) in row.iter_mut().enumerate() {
                let dx = radius.saturating_sub(x.min(width - 1 - x));
                let mut value = if is_title {
                    let shade = coverage(pill, x, y, f32::MAX) * pill_strength;
                    let shade =
                        shade.max(coverage(highlight, x, y, hover_radius) * hover_strength) as u8;
                    if shade > 0 {
                        over_ink(over_ink(title_base, [255; 3], shade), ink, *pixel as u8)
                    } else {
                        title_pixel(title, ink, alpha, *pixel as u8)
                    }
                } else if *pixel & 0x00ff_ffff == key {
                    wash
                } else {
                    *pixel | 0xff00_0000
                };
                if let Some(mask) = label_mask
                    && !is_title
                {
                    let coverage = mask[y * width + x] as u8;
                    if coverage != 0 {
                        value = over_ink(value, label_ink, coverage);
                    }
                }
                if let Some(text) = text {
                    value = over_text(value, text[x]);
                }
                *pixel = if dx == 0 || dy == 0 {
                    value
                } else {
                    let coverage =
                        (radius as f32 + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0., 1.);
                    u32::from_le_bytes(
                        value
                            .to_le_bytes()
                            .map(|channel| (f32::from(channel) * coverage).round() as u8),
                    )
                };
            }
        }
        images.blend(pixels, width, height);
    }
}

fn over_text(base: u32, text: [u8; 4]) -> u32 {
    match text[3] {
        0 => base,
        255 => u32::from_le_bytes(text),
        alpha => {
            let remaining = 255 - u16::from(alpha);
            let base = base.to_le_bytes();
            u32::from_le_bytes(std::array::from_fn(|i| {
                text[i].saturating_add(((u16::from(base[i]) * remaining + 127) / 255) as u8)
            }))
        }
    }
}

fn coverage(area: Option<Bounds>, x: usize, y: usize, radius: f32) -> f32 {
    let Some(area) = area.filter(|rect| rect.contains(x as i32, y as i32)) else {
        return 0.;
    };
    let radius = radius.min(area.height.min(area.width) as f32 / 2.);
    let x = x as f32 + 0.5;
    let y = y as f32 + 0.5;
    let dx = x - x.clamp(area.x as f32 + radius, area.right() as f32 - radius);
    let dy = y - y.clamp(area.y as f32 + radius, area.bottom() as f32 - radius);
    (radius + 0.5 - dx.hypot(dy)).clamp(0., 1.)
}

fn over_ink(base: u32, [r, g, b]: [u8; 3], coverage: u8) -> u32 {
    let alpha = u16::from(coverage);
    let under = base.to_le_bytes();
    let over = [b, g, r, 255];
    u32::from_le_bytes(std::array::from_fn(|i| {
        ((u16::from(under[i]) * (255 - alpha) + u16::from(over[i]) * alpha + 127) / 255) as u8
    }))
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

    #[test]
    fn glass_label_edges_blend_with_the_wash_without_green_key_pixels() {
        let glass = premultiplied([32; 3], 90);
        assert_eq!(
            over_ink(glass, [240; 3], 124).to_le_bytes(),
            [122, 122, 122, 170]
        );
        assert_eq!(
            over_ink(glass, [240; 3], 255).to_le_bytes(),
            [240, 240, 240, 255]
        );
    }
}

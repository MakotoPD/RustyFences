use super::super::{
    Ole, icons,
    system::{Look, hex_rgba},
    window,
};
use gpui::{
    BgraImage, Hsla, ImageFrame, RenderImage, Rgba, Window,
    WindowBackgroundAppearance as Background,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rf_ui::look::{Look as PopupLook, Popup};
use rustyfences::layout::Material;
use std::{sync::Arc, time::Duration};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, IWICBitmapSource, IWICImagingFactory, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::SystemServices::SS_BLACKRECT;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, WINDOW_STYLE, WS_DISABLED,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Interface, w};

pub fn app_icon() -> Option<Arc<RenderImage>> {
    with_artwork_factory(|factory| {
        let icon = window::application_icon(128, 128).ok()?;
        // SAFETY: WIC copies the shared icon resource while it is valid. The app owns no HICON here.
        let bitmap = unsafe { factory.CreateBitmapFromHICON(icon) }.ok()?;
        render_image(icons::wic_to_bgra(factory, bitmap.cast().ok()?, 128).ok()?)
    })
}

pub struct WelcomeWallpaper {
    pub sharp: Arc<RenderImage>,
    pub frosted: Arc<RenderImage>,
    pub diffuse: Arc<RenderImage>,
}

pub fn welcome_wallpaper() -> Option<WelcomeWallpaper> {
    with_artwork_factory(|factory| {
        let bytes = include_bytes!("../../../assets/showcase/wallpaper-preview.jpg");
        // SAFETY: The encoded image bytes live for the entire process. The stream and decoder
        // remain alive while WIC converts their first frame in the same COM apartment.
        unsafe {
            let stream = factory.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;
            let decoder = factory
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
                .ok()?;
            let frame: IWICBitmapSource = decoder.GetFrame(0).ok()?.cast().ok()?;
            let raster =
                |width| render_image(icons::wic_to_bgra(factory, frame.clone(), width).ok()?);
            let sharp = raster(1280)?;
            // These smaller versions soften the wallpaper when the sample fence draws them
            // at the same scale as the rest of the preview.
            let frosted = raster(88).unwrap_or_else(|| sharp.clone());
            let diffuse = raster(24).unwrap_or_else(|| frosted.clone());
            Some(WelcomeWallpaper {
                sharp,
                frosted,
                diffuse,
            })
        }
    })
}

fn with_artwork_factory<T>(load: impl FnOnce(&IWICImagingFactory) -> Option<T>) -> Option<T> {
    // SAFETY: Successful OLE initialization is balanced by this thread-local guard.
    // The WIC factory and its results stay on the calling thread during decoding.
    let _ole = unsafe { OleInitialize(None) }.ok().map(|()| Ole);
    let factory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
    load(&factory)
}

fn render_image(pixels: icons::Image) -> Option<Arc<RenderImage>> {
    let image =
        BgraImage::from_premultiplied_bgra(pixels.width, pixels.height, pixels.bgra).ok()?;
    Some(Arc::new(RenderImage::from_frames([ImageFrame {
        image,
        delay: Duration::ZERO,
    }])))
}

pub struct DesktopShade(HWND);

impl DesktopShade {
    pub fn behind(dialog: &Window) -> Option<Self> {
        let dialog = HWND(hwnd(dialog) as *mut _);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: The dialog belongs to this UI thread. The monitor information buffer has
        // the size expected by Win32, and the monitor handle is used only for this lookup.
        if !unsafe {
            GetMonitorInfoW(
                MonitorFromWindow(dialog, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
        }
        .as_bool()
        {
            return None;
        }
        let bounds = info.rcMonitor;
        // SAFETY: STATIC is a system class. The shade is created hidden, without an owner
        // or a borrowed parameter, and its handle is kept on the creating UI thread.
        let shade = Self(unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("STATIC"),
                w!(""),
                WS_POPUP | WS_DISABLED | WINDOW_STYLE(SS_BLACKRECT.0),
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                None,
                None,
                None,
                None,
            )
            .ok()?
        });
        // SAFETY: Both windows are live on this thread. Set opacity before showing the
        // shade directly behind the dialog, without taking focus or changing its bounds.
        unsafe {
            SetLayeredWindowAttributes(shade.0, COLORREF(0), 54, LWA_ALPHA).ok()?;
            SetWindowPos(
                shade.0,
                Some(dialog),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
            .ok()?;
        }
        Some(shade)
    }
}

impl Drop for DesktopShade {
    fn drop(&mut self) {
        // SAFETY: The shade is owned by this guard and dropped on its creating UI thread.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub window: Hsla,
    pub card: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub border: Hsla,
    pub divider: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub danger: Hsla,
}

fn color(value: &str, fallback: [u8; 3]) -> Hsla {
    let [r, g, b, fallback_alpha] =
        hex_rgba(value).unwrap_or([fallback[0], fallback[1], fallback[2], 255]);
    Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: fallback_alpha as f32 / 255.,
    }
    .into()
}

impl Palette {
    pub fn from(look: &Look) -> Self {
        let c = &look.colors;
        let base = look.chrome();
        let wash = |value: &str, alpha| {
            if hex_rgba(value).is_some() {
                color(value, base.card)
            } else {
                gpui::hsla(0., 0., if look.dark() { 1. } else { 0. }, alpha)
            }
        };
        Self {
            window: color(&c.window, base.window),
            card: color(&c.card, base.card),
            text: color(&c.text, base.text),
            muted: color(&c.text_secondary, base.muted),
            accent: color("", base.accent),
            accent_text: color(&c.accent_text, base.accent_text),
            border: wash(&c.border, 0.10),
            divider: wash(&c.divider, 0.08),
            hover: wash(&c.hover, 0.08),
            pressed: wash(&c.pressed, 0.12),
            danger: color(&c.danger, base.danger),
        }
    }
}

pub fn apply_controls(app: &mut gpui::App, look: &Look) {
    let p = Palette::from(look);
    app.set_global(rf_ui::Theme {
        dark: look.dark(),
        material: rf_ui::look::Material::Automatic,
        card: p.card,
        text: p.text,
        text_secondary: p.muted,
        border: p.border,
        accent: p.accent,
        font_family: look.font.clone().into(),
        animations: if look.animations() { || true } else { || false },
    });
}

pub fn popup(look: &Look, glass: bool) -> Popup {
    use rf_ui::look::Material as M;
    let mode = match look.menu_material.as_str() {
        "mica" => M::Mica,
        "micaalt" | "mica_alt" => M::MicaAlt,
        "glass" => M::Glass,
        "acrylic" => M::Acrylic,
        "solid" => M::Solid,
        _ => M::Automatic,
    };
    if look.theme == "black" && mode != M::Glass {
        Popup::Plain
    } else {
        mode.resolve(glass, false, true, true)
    }
}

pub fn popup_fill(look: &Look, surface: Popup, glass_ready: bool) -> Hsla {
    let p = Palette::from(look);
    PopupLook {
        dark: look.dark(),
        card: p.card,
        tint_glass: !matches!(
            look.colors.card.to_ascii_uppercase().as_str(),
            "" | "#2C2C2C" | "#F9F9F9"
        ),
        black_ground: (look.theme == "black").then_some(gpui::black()),
    }
    .fill(surface, !glass_ready)
}

pub fn window_background(look: &Look, material: Material) -> Background {
    match look.material(material) {
        Material::Glass => Background::MicaBackdrop,
        Material::MicaAlt => Background::MicaAltBackdrop,
        Material::Blur | Material::LiquidGlass => Background::Blurred,
        _ => Background::Opaque,
    }
}

pub fn hwnd(window: &Window) -> isize {
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

pub fn style(handle: isize, dark: bool, small: bool) {
    let window = HWND(handle as *mut _);
    let use_dark = i32::from(dark);
    let corners = if small {
        DWMWCP_ROUNDSMALL
    } else {
        DWMWCP_ROUND
    };
    // SAFETY: GPUI owns the window. Both DWM attributes borrow initialized 32-bit values.
    unsafe {
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const use_dark).cast(),
            4,
        );
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corners).cast(),
            4,
        );
    }
}

pub struct Glass {
    hwnd: isize,
    ready: bool,
}

impl Glass {
    pub fn start(hwnd: isize, dark: bool) -> Option<Self> {
        if hwnd == 0 {
            return None;
        }
        if rf_glass::attach(hwnd, dark) {
            Some(Self { hwnd, ready: false })
        } else {
            rf_glass::detach(hwnd);
            None
        }
    }

    pub fn ready(&self) -> bool {
        self.ready
    }

    pub fn poll(&mut self, window: &mut Window, fallback: Background) -> bool {
        let next = match rf_glass::state(self.hwnd) {
            rf_glass::GlassState::Starting => return true,
            rf_glass::GlassState::Running => true,
            _ => false,
        };
        if self.ready != next {
            self.ready = next;
            window.set_background_appearance(if next {
                Background::Transparent
            } else {
                fallback
            });
        }
        next
    }
}

impl Drop for Glass {
    fn drop(&mut self) {
        rf_glass::detach(self.hwnd);
    }
}

use super::super::system::{Look, hex_rgba};
use gpui::{Hsla, Rgba, Window, WindowBackgroundAppearance as Background};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rf_ui::look::{Look as PopupLook, Popup};
use rustyfences::layout::Material;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::*;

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

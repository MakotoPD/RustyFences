use super::{
    chrome::{self, Font},
    menu::{self, Mark, Row},
    system::{self, ChromeColors, Look, color, dpi, px, wide},
};
use rustyfences::layout::{Appearance, Bounds, GlassAppearance, Material, Theme};
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, GetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

const HEADING: i32 = 100;
const STATUS: i32 = 101;
const THEME: i32 = 110;
const MATERIAL: i32 = 111;
const ACCENT: i32 = 112;
const FONT: i32 = 113;
const TEXT_SIZE: i32 = 114;
const FOLLOW_TEXT: i32 = 115;
const OPACITY: i32 = 116;
const DENSITY: i32 = 117;
const GLASS_SETTINGS: i32 = 118;
const ITEM_DENSITY: i32 = 127;
const ANIMATIONS: i32 = 128;
const TEXT_VALUE: i32 = 134;
const OPACITY_VALUE: i32 = 136;
const FROST: i32 = 140;
const TINT: i32 = 141;
const REFRACTION: i32 = 142;
const SATURATION: i32 = 143;
const SURFACE: i32 = 144;
const FOLLOW_GLASS: i32 = 145;
const RESET_GLASS: i32 = 146;
const TBM_GETPOS: u32 = WM_USER;
const USER_DATA: WINDOW_LONG_PTR_INDEX =
    WINDOW_LONG_PTR_INDEX((size_of::<isize>() + size_of::<DLGPROC>()) as i32);

const THEMES: [(Theme, &str); 4] = [
    (Theme::Host, "Follow RustyFiles"),
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
    (Theme::Black, "Black (OLED)"),
];

const MATERIALS: [(Material, &str); 6] = [
    (Material::Host, "Follow RustyFiles"),
    (Material::LiquidGlass, "Liquid Glass"),
    (Material::Blur, "Acrylic blur"),
    (Material::Glass, "Mica"),
    (Material::MicaAlt, "Mica Alt"),
    (Material::Solid, "Solid"),
];

const DENSITIES: [(Option<bool>, &str); 3] = [
    (None, "Follow RustyFiles"),
    (Some(false), "Standard"),
    (Some(true), "Compact"),
];
const MOTION: [(Option<bool>, &str); 3] = [
    (None, "Follow RustyFiles"),
    (Some(true), "On"),
    (Some(false), "Off"),
];
const GLASS_CONTROLS: [i32; 5] = [FROST, TINT, REFRACTION, SATURATION, SURFACE];

fn name<T: PartialEq>(choices: &[(T, &'static str)], value: T) -> &'static str {
    choices
        .iter()
        .find(|(choice, _)| *choice == value)
        .map_or("", |(_, label)| *label)
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Appearance,
    Glass,
}

struct Skin {
    look: Look,
    colors: ChromeColors,
    font: Font,
    heading: Font,
    window: HBRUSH,
    card: HBRUSH,
    dpi: u32,
    liquid: bool,
}

impl Skin {
    fn new(look: Look, material: Material, dpi: u32) -> Self {
        let colors = look.chrome();
        // SAFETY: Both brushes are owned by this Skin until the dialog replaces it or is gone.
        let (window, card) = unsafe {
            (
                CreateSolidBrush(color(colors.window)),
                CreateSolidBrush(color(colors.card)),
            )
        };
        let liquid = look.material(material) == Material::LiquidGlass;
        // The small settings panel caps its own text just below its fixed-height fields.
        let mut text = look.clone();
        text.text_percent = text.text_percent.min(150);
        Self {
            look,
            colors,
            font: Font::new(&text, 14, dpi, false),
            heading: Font::new(&text, 22, dpi, true),
            window,
            card,
            dpi,
            liquid,
        }
    }
}

impl Drop for Skin {
    fn drop(&mut self) {
        // SAFETY: These two brushes were created and owned by this Skin.
        unsafe {
            let _ = DeleteObject(self.window.into());
            let _ = DeleteObject(self.card.into());
        }
    }
}

struct State<'a> {
    appearance: RefCell<Appearance>,
    host: &'a Look,
    skin: RefCell<Option<Skin>>,
    available: bool,
    page: Page,
}

pub fn open(
    owner: HWND,
    appearance: Appearance,
    host: &Look,
    available: bool,
) -> Result<Option<Appearance>, String> {
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_BAR_CLASSES,
    };
    // SAFETY: The control descriptor is initialized and lives through this synchronous call.
    if !unsafe { InitCommonControlsEx(&controls) }.as_bool() {
        return Err("The Windows sliders could not be initialized.".into());
    }
    run(owner, appearance, host, available, Page::Appearance)
}

fn run(
    owner: HWND,
    appearance: Appearance,
    host: &Look,
    available: bool,
    page: Page,
) -> Result<Option<Appearance>, String> {
    let state = State {
        appearance: RefCell::new(appearance),
        host,
        skin: RefCell::new(None),
        available,
        page,
    };
    // SAFETY: State is caller-owned and live through the modal loop. The integer resource IDs
    // identify settings dialog templates compiled into this executable.
    let result = unsafe {
        let module = GetModuleHandleW(None).map_err(|error| error.to_string())?;
        let resource = if page == Page::Appearance { 101 } else { 102 };
        DialogBoxParamW(
            Some(module.into()),
            PCWSTR(resource as *const u16),
            Some(owner),
            Some(proc),
            LPARAM((&raw const state) as isize),
        )
    };
    match result {
        -1 => Err(windows::core::Error::from_thread().to_string()),
        1 => Ok(Some(state.appearance.into_inner())),
        _ => Ok(None),
    }
}

fn label(dialog: HWND, id: i32, title: &str) {
    let title = wide(title);
    // SAFETY: SetDlgItemTextW copies the terminated label into the child control.
    unsafe {
        let _ = SetDlgItemTextW(dialog, id, PCWSTR(title.as_ptr()));
    }
}

fn set_slider(dialog: HWND, id: i32, min: u16, max: u16, value: u16) {
    // SAFETY: The messages target the native trackbar's own non-pointer range and position.
    unsafe {
        SendDlgItemMessageW(
            dialog,
            id,
            TBM_SETRANGE,
            WPARAM(1),
            LPARAM((isize::from(max as i16) << 16) | isize::from(min as i16)),
        );
        SendDlgItemMessageW(dialog, id, TBM_SETPOS, WPARAM(1), LPARAM(value as isize));
    }
}

fn repaint(dialog: HWND) {
    // SAFETY: Requests client and child redraws without moving or touching other windows.
    unsafe {
        let _ = RedrawWindow(Some(dialog), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

impl State<'_> {
    fn update(&self, dialog: HWND) {
        let appearance = self.appearance.borrow().clone();
        let look = self.host.resolved(&appearance);
        let scale = dpi(dialog);
        let same_skin = self.skin.borrow().as_ref().is_some_and(|skin| {
            skin.look == look
                && skin.dpi == scale
                && skin.liquid == (look.material(appearance.material) == Material::LiquidGlass)
        });
        if !same_skin {
            let skin = Skin::new(look.clone(), appearance.material, scale);
            system::backdrop(dialog, Material::Solid, look.dark());
            // SAFETY: The child controls borrow these fonts until they are explicitly replaced or
            // destroyed. Keep the old Skin alive until every control is using the new fonts.
            unsafe {
                for id in (120..=126)
                    .chain([HEADING, STATUS, 129, 130, TEXT_VALUE, OPACITY_VALUE])
                    .chain(150..=154)
                {
                    if let Ok(child) = GetDlgItem(Some(dialog), id) {
                        let font = if id == HEADING {
                            &skin.heading
                        } else {
                            &skin.font
                        };
                        SendMessageW(
                            child,
                            WM_SETFONT,
                            Some(WPARAM(font.raw().0 as usize)),
                            Some(LPARAM(0)),
                        );
                    }
                }
            }
            self.skin.replace(Some(skin));
        }

        match self.page {
            Page::Appearance => {
                label(
                    dialog,
                    STATUS,
                    if self.available {
                        "Applies to all fences"
                    } else {
                        "RustyFiles appearance is unavailable. Using defaults."
                    },
                );
                label(dialog, THEME, name(&THEMES, appearance.theme));
                label(dialog, MATERIAL, name(&MATERIALS, appearance.material));
                label(
                    dialog,
                    ACCENT,
                    if appearance.accent.is_some() {
                        "Custom color"
                    } else {
                        "Follow RustyFiles"
                    },
                );
                label(
                    dialog,
                    FONT,
                    appearance.font.as_deref().unwrap_or("Follow RustyFiles"),
                );
                label(dialog, DENSITY, name(&DENSITIES, appearance.compact_menus));
                label(
                    dialog,
                    ITEM_DENSITY,
                    name(&DENSITIES, appearance.compact_items),
                );
                label(dialog, ANIMATIONS, name(&MOTION, appearance.animations));
                set_slider(dialog, TEXT_SIZE, 80, 175, look.text_percent);
                set_slider(dialog, OPACITY, 0, 100, u16::from(appearance.title_opacity));
                label(dialog, TEXT_VALUE, &format!("{}%", look.text_percent));
                label(
                    dialog,
                    OPACITY_VALUE,
                    &format!("{}%", appearance.title_opacity),
                );
            }
            Page::Glass => {
                let glass = look.glass();
                label(
                    dialog,
                    STATUS,
                    if appearance.glass.is_some() {
                        "Custom settings for every Liquid Glass fence"
                    } else if self.available {
                        "Following RustyFiles when Liquid Glass is active"
                    } else {
                        "Using the default Liquid Glass settings"
                    },
                );
                let values = [
                    glass.frost,
                    glass.tint,
                    glass.refraction,
                    glass.saturation,
                    glass.surface,
                ];
                for (id, value) in GLASS_CONTROLS.into_iter().zip(values) {
                    set_slider(dialog, id, 0, 100, u16::from(value));
                    label(dialog, id + 10, &format!("{value}%"));
                }
            }
        }
        repaint(dialog);
    }

    fn select<T: Copy + PartialEq>(
        &self,
        dialog: HWND,
        id: i32,
        choices: &[(T, &str)],
        current: T,
    ) -> Option<T> {
        let rows = choices
            .iter()
            .map(|(value, title)| Row::choice(*title, Mark::None, *value == current, *value))
            .collect();
        self.popup(dialog, id, rows)
    }

    fn popup<T>(&self, dialog: HWND, id: i32, rows: Vec<Row<T>>) -> Option<T> {
        let appearance = self.appearance.borrow().clone();
        let look = self.host.resolved(&appearance);
        let mut area = RECT::default();
        // SAFETY: The button belongs to this dialog. GetWindowRect writes its screen position.
        unsafe {
            GetWindowRect(GetDlgItem(Some(dialog), id).ok()?, &mut area).ok()?;
        }
        menu::open(
            dialog,
            POINT {
                x: area.left,
                y: area.bottom + 2,
            },
            rows,
            &look,
            look.material(appearance.material) == Material::LiquidGlass,
        )
    }

    fn command(&self, dialog: HWND, id: i32) -> bool {
        let mut next = self.appearance.borrow().clone();
        let look = self.host.resolved(&next);
        match id {
            THEME => {
                if let Some(theme) = self.select(dialog, id, &THEMES, next.theme) {
                    next.theme = theme;
                }
            }
            MATERIAL => {
                if let Some(material) = self.select(dialog, id, &MATERIALS, next.material) {
                    next.material = material;
                }
            }
            ACCENT | FONT => {
                let follow = if id == ACCENT {
                    next.accent.is_none()
                } else {
                    next.font.is_none()
                };
                let title = if id == ACCENT {
                    "Choose color…"
                } else {
                    "Choose font…"
                };
                let rows = vec![
                    Row::choice("Follow RustyFiles", Mark::None, follow, true),
                    Row::item(title, Mark::Edit, false),
                ];
                match (id, self.popup(dialog, id, rows)) {
                    (ACCENT, Some(true)) => next.accent = None,
                    (FONT, Some(true)) => next.font = None,
                    (ACCENT, Some(false)) => {
                        if let Some(color) = system::pick_color(dialog, look.accent()) {
                            next.accent = Some(color);
                        }
                    }
                    (FONT, Some(false)) => {
                        if let Some(font) = system::pick_font(dialog, &look.font) {
                            next.font = Some(font);
                        }
                    }
                    _ => {}
                }
            }
            DENSITY => {
                if let Some(compact) = self.select(dialog, id, &DENSITIES, next.compact_menus) {
                    next.compact_menus = compact;
                }
            }
            ITEM_DENSITY => {
                if let Some(compact) = self.select(dialog, id, &DENSITIES, next.compact_items) {
                    next.compact_items = compact;
                }
            }
            ANIMATIONS => {
                if let Some(animate) = self.select(dialog, id, &MOTION, next.animations) {
                    next.animations = animate;
                }
            }
            FOLLOW_TEXT => next.text_percent = None,
            FOLLOW_GLASS => next.glass = None,
            RESET_GLASS => next.glass = Some(GlassAppearance::default()),
            GLASS_SETTINGS => {
                match run(dialog, next.clone(), self.host, self.available, Page::Glass) {
                    Ok(Some(chosen)) => next.glass = chosen.glass,
                    Ok(None) => {}
                    Err(error) => super::report(Some(dialog), &error),
                }
            }
            _ => return false,
        }
        self.appearance.replace(next);
        self.update(dialog);
        true
    }

    fn scroll(&self, dialog: HWND, slider: HWND) {
        // SAFETY: The dialog receives the trackbar handle via WM_HSCROLL. This message reads the
        // position without pointer arguments.
        let (id, value) = unsafe {
            (
                GetDlgCtrlID(slider),
                SendMessageW(slider, TBM_GETPOS, None, None).0 as u16,
            )
        };
        let mut draft = self.appearance.borrow_mut();
        let label_id = match id {
            TEXT_SIZE => {
                draft.text_percent = Some(value.clamp(80, 175));
                TEXT_VALUE
            }
            OPACITY => {
                draft.title_opacity = value.min(100) as u8;
                OPACITY_VALUE
            }
            FROST..=SURFACE => {
                let glass = draft.glass.get_or_insert_with(|| self.host.glass());
                let field = match id {
                    FROST => &mut glass.frost,
                    TINT => &mut glass.tint,
                    REFRACTION => &mut glass.refraction,
                    SATURATION => &mut glass.saturation,
                    _ => &mut glass.surface,
                };
                *field = value.min(100) as u8;
                id + 10
            }
            _ => return,
        };
        drop(draft);
        label(dialog, label_id, &format!("{value}%"));
        if self.page == Page::Glass {
            label(
                dialog,
                STATUS,
                "Custom settings for every Liquid Glass fence",
            );
        }
        // SAFETY: Invalidation only requests painting of the trackbar whose thumb moved.
        unsafe {
            let _ = InvalidateRect(Some(slider), None, false);
        }
    }

    fn paint_cards(&self, dialog: HWND) {
        let skin = self.skin.borrow();
        let Some(skin) = skin.as_ref() else {
            return;
        };
        let (colors, dpi) = (&skin.colors, skin.dpi);
        // SAFETY: BeginPaint and EndPaint are paired
        // on this dialog, and MapDialogRect writes only the supplied local rectangles.
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(dialog, &mut paint);
            let mut client = RECT::default();
            let _ = GetClientRect(dialog, &mut client);
            chrome::box_fill(dc, client, colors.window);
            let marks = if self.page == Page::Appearance {
                &[
                    Mark::Color,
                    Mark::Stack,
                    Mark::Color,
                    Mark::Edit,
                    Mark::Sort,
                    Mark::Draw,
                    Mark::Icon(rustyfences::layout::Icon::Grid),
                    Mark::Sort,
                    Mark::Open,
                ][..]
            } else {
                &[
                    Mark::Icon(rustyfences::layout::Icon::Star),
                    Mark::Color,
                    Mark::Stack,
                    Mark::Color,
                    Mark::Draw,
                ][..]
            };
            for (row, mark) in marks.iter().enumerate() {
                let top = 56 + row as i32 * 28;
                let mut card = RECT {
                    left: 14,
                    top,
                    right: 344,
                    bottom: top + 26,
                };
                let mut origin = RECT {
                    left: 24,
                    top: top + 13,
                    right: 0,
                    bottom: 0,
                };
                let _ = MapDialogRect(dialog, &mut card);
                let _ = MapDialogRect(dialog, &mut origin);
                chrome::rounded(dc, card, px(6, dpi) as i32, colors.card, colors.border);
                let size = px(16, dpi);
                mark.draw(
                    dc,
                    Bounds {
                        x: origin.left,
                        y: origin.top - size as i32 / 2,
                        width: size,
                        height: size,
                    },
                    colors.text,
                );
            }
            let _ = EndPaint(dialog, &paint);
        }
    }
}

fn draw_button(item: &DRAWITEMSTRUCT, skin: &Skin) {
    let id = item.CtlID as i32;
    let c = &skin.colors;
    let primary = id == IDOK.0;
    let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
    let focused = item.itemState.0 & ODS_FOCUS.0 != 0;
    let dropdown = matches!(
        id,
        THEME | MATERIAL | ACCENT | FONT | DENSITY | ITEM_DENSITY | ANIMATIONS
    );
    let fill = if primary {
        if pressed {
            system::blend(c.accent, c.accent_text, 42)
        } else {
            c.accent
        }
    } else if pressed {
        c.pressed
    } else if focused {
        c.hover
    } else {
        c.card
    };
    let ink = if primary { c.accent_text } else { c.text };
    let border = if focused {
        if primary { c.accent_text } else { c.accent }
    } else if primary {
        fill
    } else {
        c.border
    };
    let area = item.rcItem;
    let mut buffer = [0; 128];
    // SAFETY: The native button owns the label and GetWindowTextW writes into this local buffer.
    let count = unsafe { GetWindowTextW(item.hwndItem, &mut buffer) }.max(0) as usize;
    let title = String::from_utf16_lossy(&buffer[..count]);
    let p = |value| px(value, skin.dpi) as i32;
    let radius = if skin.liquid {
        (area.bottom - area.top) / 2
    } else {
        p(5)
    };
    chrome::box_fill(
        item.hDC,
        area,
        if dropdown || id == FOLLOW_TEXT {
            c.card
        } else {
            c.window
        },
    );
    chrome::rounded(item.hDC, area, radius, fill, border);
    if dropdown {
        skin.font.draw(
            item.hDC,
            RECT {
                left: area.left + p(10),
                right: area.right - p(26),
                ..area
            },
            &title,
            ink,
            DT_LEFT,
        );
        let size = px(14, skin.dpi);
        Mark::Chevron.draw(
            item.hDC,
            Bounds {
                x: area.right - p(19),
                y: (area.top + area.bottom - size as i32) / 2,
                width: size,
                height: size,
            },
            c.muted,
        );
    } else {
        skin.font.draw(item.hDC, area, &title, ink, DT_CENTER);
    }
}

fn draw_slider(draw: &NMCUSTOMDRAW, skin: &Skin) {
    let slider = draw.hdr.hwndFrom;
    let mut thumb = RECT::default();
    let mut channel = RECT::default();
    let mut area = RECT::default();
    // SAFETY: The callback is for the trackbar itself. These synchronous messages write local
    // RECTs. Focus and capture are queried for this UI thread only.
    let (focused, held) = unsafe {
        let _ = GetClientRect(slider, &mut area);
        SendMessageW(
            slider,
            TBM_GETTHUMBRECT,
            None,
            Some(LPARAM((&raw mut thumb) as isize)),
        );
        SendMessageW(
            slider,
            TBM_GETCHANNELRECT,
            None,
            Some(LPARAM((&raw mut channel) as isize)),
        );
        (GetFocus() == slider, GetCapture() == slider)
    };
    let c = &skin.colors;
    let p = |value| px(value, skin.dpi) as i32;
    let center = (thumb.left + thumb.right) / 2;
    let y = (area.top + area.bottom) / 2;
    chrome::box_fill(draw.hdc, area, c.card);
    if focused {
        chrome::rounded(draw.hdc, area, p(6), c.card, c.accent);
    }
    let lane = RECT {
        left: channel.left,
        top: y - p(2),
        right: channel.right,
        bottom: y + p(2),
    };
    chrome::rounded(draw.hdc, lane, p(2), c.pressed, c.pressed);
    chrome::rounded(
        draw.hdc,
        RECT {
            right: center,
            ..lane
        },
        p(2),
        c.accent,
        c.accent,
    );
    let (half_w, half_h) = if skin.liquid {
        (p(if held { 13 } else { 10 }), p(6))
    } else {
        (p(8), p(8))
    };
    let frame = RECT {
        left: center - half_w,
        right: center + half_w,
        top: y - half_h,
        bottom: y + half_h,
    };
    let fill = if skin.liquid { [240; 3] } else { c.card };
    chrome::rounded(
        draw.hdc,
        frame,
        half_h,
        fill,
        if skin.liquid { c.muted } else { c.border },
    );
    if !skin.liquid {
        chrome::rounded(
            draw.hdc,
            RECT {
                left: center - p(4),
                top: y - p(4),
                right: center + p(4),
                bottom: y + p(4),
            },
            p(4),
            c.accent,
            c.accent,
        );
    }
}

unsafe extern "system" fn proc(dialog: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // SAFETY: The dialog's user data points to a State owned by the synchronous modal caller.
    // The paint and notification structs are Win32-owned and used only during their messages.
    unsafe {
        if message == WM_INITDIALOG {
            SetWindowLongPtrW(dialog, USER_DATA, lp.0);
            (&*(lp.0 as *const State<'_>)).update(dialog);
            return 1;
        }
        let Some(state) = (GetWindowLongPtrW(dialog, USER_DATA) as *const State<'_>).as_ref()
        else {
            return 0;
        };
        match message {
            WM_CTLCOLORSTATIC => {
                let skin = state.skin.borrow();
                let Some(skin) = skin.as_ref() else {
                    return 0;
                };
                let id = GetDlgCtrlID(HWND(lp.0 as *mut _));
                let dc = HDC(wp.0 as *mut _);
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(
                    dc,
                    color(if id == STATUS || id >= TEXT_VALUE {
                        skin.colors.muted
                    } else {
                        skin.colors.text
                    }),
                );
                return if matches!(id, HEADING | STATUS) {
                    skin.window.0 as isize
                } else {
                    skin.card.0 as isize
                };
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => state.paint_cards(dialog),
            WM_DPICHANGED => {
                let _ = PostMessageW(Some(dialog), WM_APP, WPARAM(0), LPARAM(0));
                return 0;
            }
            WM_APP => state.update(dialog),
            WM_DRAWITEM if lp.0 != 0 => {
                let item = &*(lp.0 as *const DRAWITEMSTRUCT);
                if let Some(skin) = state.skin.borrow().as_ref() {
                    draw_button(item, skin);
                }
            }
            WM_NOTIFY if lp.0 != 0 => {
                let header = &*(lp.0 as *const NMHDR);
                let id = header.idFrom as i32;
                if header.code == NM_CUSTOMDRAW
                    && (matches!(id, TEXT_SIZE | OPACITY) || GLASS_CONTROLS.contains(&id))
                {
                    let draw = &*(lp.0 as *const NMCUSTOMDRAW);
                    if draw.dwDrawStage == CDDS_PREPAINT
                        && let Some(skin) = state.skin.borrow().as_ref()
                    {
                        draw_slider(draw, skin);
                        SetWindowLongPtrW(
                            dialog,
                            WINDOW_LONG_PTR_INDEX(0),
                            CDRF_SKIPDEFAULT as isize,
                        );
                        return 1;
                    }
                }
                return 0;
            }
            WM_HSCROLL if lp.0 != 0 => state.scroll(dialog, HWND(lp.0 as *mut _)),
            WM_CLOSE => {
                let _ = EndDialog(dialog, 0);
            }
            WM_COMMAND => {
                let id = i32::from(wp.0 as u16);
                if id == IDOK.0 || id == IDCANCEL.0 {
                    let _ = EndDialog(dialog, isize::from(id == IDOK.0));
                } else {
                    return isize::from(state.command(dialog, id));
                }
            }
            _ => return 0,
        }
    }
    1
}

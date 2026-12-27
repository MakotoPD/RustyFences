use super::{
    chrome::{self, Font},
    icons,
    system::{ChromeColors, Look, color, dpi, px, wide},
};
use rustyfences::layout::{Bounds, Icon};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PWSTR;

#[derive(Clone, Copy)]
pub enum Mark {
    None,
    Icon(Icon),
    Add,
    Draw,
    Settings,
    Close,
    Open,
    Remove,
    Edit,
    Color,
    Reset,
    Stack,
    Sort,
    Check,
    Chevron,
}

impl Mark {
    pub fn draw(self, dc: HDC, area: Bounds, ink: [u8; 3]) {
        let strokes: &[&[(i32, i32)]] = match self {
            Self::None => return,
            Self::Icon(icon) => return icons::draw_preset(dc, area, icon, ink),
            Self::Add => &[&[(4, 12), (20, 12)], &[(12, 4), (12, 20)]],
            Self::Draw => &[
                &[(3, 10), (3, 4), (9, 4)],
                &[(15, 4), (21, 4), (21, 10)],
                &[(21, 15), (21, 21), (15, 21)],
                &[(9, 21), (3, 21), (3, 15)],
            ],
            Self::Settings => &[
                &[
                    (10, 2),
                    (14, 2),
                    (15, 5),
                    (18, 6),
                    (21, 6),
                    (23, 10),
                    (21, 12),
                    (21, 14),
                    (22, 16),
                    (20, 20),
                    (17, 19),
                    (15, 20),
                    (14, 23),
                    (10, 23),
                    (9, 20),
                    (7, 19),
                    (4, 20),
                    (2, 16),
                    (4, 14),
                    (4, 11),
                    (2, 9),
                    (4, 5),
                    (7, 6),
                    (9, 5),
                    (10, 2),
                ],
                &[
                    (12, 8),
                    (16, 10),
                    (16, 14),
                    (12, 17),
                    (8, 14),
                    (8, 10),
                    (12, 8),
                ],
            ],
            Self::Close => &[&[(6, 6), (18, 18)], &[(18, 6), (6, 18)]],
            Self::Open => &[
                &[(11, 5), (4, 5), (4, 20), (19, 20), (19, 13)],
                &[(10, 13), (21, 3), (14, 3)],
                &[(21, 10), (21, 3)],
            ],
            Self::Remove => &[
                &[(3, 6), (21, 6)],
                &[(8, 6), (9, 3), (15, 3), (16, 6)],
                &[(6, 6), (7, 20), (17, 20), (18, 6)],
            ],
            Self::Edit => &[
                &[(4, 15), (16, 3), (21, 8), (9, 20), (3, 21), (4, 15)],
                &[(13, 6), (18, 11)],
            ],
            Self::Color => &[&[
                (12, 3),
                (19, 12),
                (20, 16),
                (17, 20),
                (12, 21),
                (7, 20),
                (4, 16),
                (5, 12),
                (12, 3),
            ]],
            Self::Reset => &[
                &[(3, 5), (3, 11), (9, 11)],
                &[
                    (3, 11),
                    (7, 5),
                    (12, 3),
                    (18, 5),
                    (21, 10),
                    (21, 15),
                    (17, 20),
                    (11, 21),
                    (7, 19),
                ],
            ],
            Self::Stack => &[
                &[(3, 3), (16, 3), (16, 16), (3, 16), (3, 3)],
                &[(8, 21), (21, 21), (21, 8)],
            ],
            Self::Sort => &[
                &[(4, 8), (8, 4), (12, 8)],
                &[(8, 4), (8, 20)],
                &[(12, 16), (16, 20), (20, 16)],
                &[(16, 4), (16, 20)],
            ],
            Self::Check => &[&[(4, 12), (9, 17), (20, 6)]],
            Self::Chevron => &[&[(5, 9), (12, 16), (19, 9)]],
        };
        icons::draw_symbol(dc, area, ink, strokes);
    }
}

pub enum Row<T> {
    Item(String, Mark, bool, T),
    Group(String, Mark, Vec<Self>),
    Separator,
}

impl<T> Row<T> {
    pub fn item(label: impl Into<String>, icon: Mark, action: T) -> Self {
        Self::choice(label, icon, false, action)
    }
    pub fn choice(label: impl Into<String>, icon: Mark, selected: bool, action: T) -> Self {
        Self::Item(label.into(), icon, selected, action)
    }
    pub fn group(label: impl Into<String>, icon: Mark, rows: Vec<Self>) -> Self {
        Self::Group(label.into(), icon, rows)
    }
}

struct NativeMenu(HMENU);

impl Drop for NativeMenu {
    fn drop(&mut self) {
        // SAFETY: This menu is owned here, including any transferred submenu handles.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

struct Entry {
    label: String,
    icon: Mark,
    checked: bool,
    separator: bool,
    width: u32,
}

struct Paint {
    entries: Vec<Entry>,
    colors: ChromeColors,
    font: Font,
    dpi: u32,
    row: u32,
    liquid: bool,
}

fn build<T>(
    rows: Vec<Row<T>>,
    paint: &mut Paint,
    actions: &mut Vec<Option<T>>,
    dc: HDC,
) -> windows::core::Result<NativeMenu> {
    // SAFETY: This function creates a new menu on the owning UI thread.
    let menu = NativeMenu(unsafe { CreatePopupMenu()? });
    for (index, row) in rows.into_iter().enumerate() {
        let (label, icon, checked, action, child) = match row {
            Row::Item(label, icon, checked, action) => (label, icon, checked, Some(action), None),
            Row::Group(label, icon, rows) => (
                label,
                icon,
                false,
                None,
                Some(build(rows, paint, actions, dc)?),
            ),
            Row::Separator => (String::new(), Mark::None, false, None, None),
        };
        let separator = action.is_none() && child.is_none();
        let mut name = wide(&label);
        let width = paint.font.measure(dc, &name[..name.len() - 1]);
        paint.entries.push(Entry {
            label,
            icon,
            checked,
            separator,
            width,
        });
        actions.push(action);
        let id = paint.entries.len();
        let info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE
                | MIIM_ID
                | MIIM_DATA
                | MIIM_STATE
                | MIIM_STRING
                | if child.is_some() {
                    MIIM_SUBMENU
                } else {
                    MENU_ITEM_MASK(0)
                },
            fType: MFT_OWNERDRAW,
            fState: if separator {
                MFS_DISABLED
            } else if checked {
                MFS_CHECKED
            } else {
                MFS_ENABLED
            },
            wID: id as u32,
            hSubMenu: child.as_ref().map_or(HMENU::default(), |child| child.0),
            dwItemData: id,
            dwTypeData: PWSTR(name.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: The owner-drawn item uses an integer index. InsertMenuItemW copies the string,
        // and a successful insertion transfers ownership of the child menu to the parent.
        unsafe {
            InsertMenuItemW(menu.0, index as u32, true, &info)?;
        }
        if let Some(child) = child {
            std::mem::forget(child);
        }
    }
    Ok(menu)
}

unsafe extern "system" fn draw_menu(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: The subclass is installed only for the synchronous menu call, with a pointer to
    // its immutable Paint. Windows owns the transient MEASUREITEMSTRUCT and DRAWITEMSTRUCT.
    unsafe {
        let paint = &*(data as *const Paint);
        if lp.0 != 0 && message == WM_MEASUREITEM && wp.0 == 0 {
            let item = &mut *(lp.0 as *mut MEASUREITEMSTRUCT);
            if item.CtlType == ODT_MENU
                && let Some(entry) = paint.entries.get(item.itemData.wrapping_sub(1))
            {
                item.itemWidth =
                    (entry.width + px(66, paint.dpi)).clamp(px(182, paint.dpi), px(430, paint.dpi));
                item.itemHeight = if entry.separator {
                    px(9, paint.dpi)
                } else {
                    paint.row
                };
                return LRESULT(1);
            }
        }
        if lp.0 != 0 && message == WM_DRAWITEM && wp.0 == 0 {
            let item = &*(lp.0 as *const DRAWITEMSTRUCT);
            if item.CtlType == ODT_MENU
                && let Some(entry) = paint.entries.get(item.itemData.wrapping_sub(1))
            {
                paint.draw(item, entry);
                return LRESULT(1);
            }
        }
        DefSubclassProc(hwnd, message, wp, lp)
    }
}

impl Paint {
    fn draw(&self, item: &DRAWITEMSTRUCT, entry: &Entry) {
        let dc = item.hDC;
        let area = item.rcItem;
        let c = &self.colors;
        let p = |value| px(value, self.dpi) as i32;
        chrome::box_fill(dc, area, c.card);
        if entry.separator {
            let middle = (area.top + area.bottom) / 2;
            chrome::box_fill(
                dc,
                RECT {
                    left: area.left + p(8),
                    right: area.right - p(8),
                    top: middle,
                    bottom: middle + 1,
                },
                c.divider,
            );
            return;
        }
        if item.itemState.0 & ODS_SELECTED.0 != 0 {
            let selected = RECT {
                left: area.left + p(3),
                right: area.right - p(3),
                top: area.top + p(2),
                bottom: area.bottom - p(2),
            };
            chrome::rounded(
                dc,
                selected,
                if self.liquid {
                    self.row as i32 / 2
                } else {
                    p(4)
                },
                c.hover,
                c.hover,
            );
        }
        let icon = Bounds {
            x: area.left + p(11),
            y: (area.top + area.bottom - p(16)) / 2,
            width: p(16) as u32,
            height: p(16) as u32,
        };
        let ink = if matches!(entry.icon, Mark::Remove) {
            c.danger
        } else {
            c.text
        };
        if entry.checked {
            Mark::Check.draw(dc, icon, c.accent);
        } else {
            entry.icon.draw(dc, icon, ink);
        }
        self.font.draw(
            dc,
            RECT {
                left: area.left + p(36),
                right: area.right - p(24),
                ..area
            },
            &entry.label,
            ink,
            DT_LEFT,
        );
    }
}

pub fn open<T>(
    owner: HWND,
    point: POINT,
    rows: Vec<Row<T>>,
    look: &Look,
    liquid: bool,
) -> Option<T> {
    let dpi = dpi(owner);
    let compact = look.compact_menus;
    let mut paint = Paint {
        entries: Vec::new(),
        colors: look.chrome(),
        font: Font::new(look, 14, dpi, false),
        dpi,
        row: (look.text_px(14, dpi) + px(if compact { 10 } else { 18 }, dpi)).max(px(
            if compact {
                24
            } else if liquid {
                34
            } else {
                32
            },
            dpi,
        )),
        liquid,
    };
    let mut actions = Vec::new();
    // SAFETY: The DC is released after measuring labels. The menu background and subclass
    // state stay alive during tracking and are both released before returning.
    let selected = unsafe {
        let dc = GetDC(Some(owner));
        if dc.is_invalid() {
            return None;
        }
        let menu = build(rows, &mut paint, &mut actions, dc);
        ReleaseDC(Some(owner), dc);
        let menu = menu.ok()?;
        let brush = CreateSolidBrush(color(paint.colors.card));
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
            hbrBack: brush,
            ..Default::default()
        };
        let _ = SetMenuInfo(menu.0, &info);
        let installed =
            SetWindowSubclass(owner, Some(draw_menu), 1, (&raw const paint) as usize).as_bool();
        let selected = if installed {
            let _ = SetForegroundWindow(owner);
            let result = TrackPopupMenu(
                menu.0,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                None,
                owner,
                None,
            );
            let _ = RemoveWindowSubclass(owner, Some(draw_menu), 1);
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
            result.0 as usize
        } else {
            0
        };
        drop(menu);
        let _ = DeleteObject(brush.into());
        selected
    };
    actions.get_mut(selected.wrapping_sub(1))?.take()
}

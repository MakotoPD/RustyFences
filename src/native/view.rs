use super::{
    icons,
    system::{Look, bounds, color, px, rect, wide},
};
use rustyfences::layout::{Bounds, Icon, ItemView, Style};
use rustyfences::placement::{Edge, ItemGrid};
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows::core::PCWSTR;

pub const HEADER: u32 = 36;
pub const GLASS_KEY: [u8; 3] = [1, 254, 1];

pub fn icon_label(icon: Icon) -> &'static str {
    match icon {
        Icon::Grid => "Grid",
        Icon::Folder => "Folder",
        Icon::Star => "Star",
        Icon::Work => "Work",
        Icon::Archive => "Archive",
        Icon::Music => "Music",
    }
}

#[derive(Clone, Debug)]
pub struct Tab {
    pub id: String,
    pub title: String,
    pub icon: Icon,
}

#[derive(Clone)]
pub struct Scene {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub paths: Vec<PathBuf>,
    pub scroll: usize,
    pub folder: bool,
    pub note: Option<String>,
    pub style: Style,
    pub look: Look,
    pub backdrop: bool,
    pub glass: bool,
    pub layered: bool,
    pub title_opacity: u8,
    pub compact: Option<Edge>,
    pub dpi: u32,
}

#[derive(Clone, Copy)]
pub enum Hit {
    Title,
    Menu,
    Tabs,
    Tab(usize),
    Item(usize),
    Resize,
    Body,
}

impl Scene {
    pub fn body_color(&self) -> [u8; 3] {
        let surface = self.look.surface();
        self.style
            .color
            .map(|rgb| mix(surface, rgb, 24))
            .unwrap_or(surface)
    }

    pub fn accent(&self) -> [u8; 3] {
        self.style.color.unwrap_or_else(|| self.look.accent())
    }

    pub fn title_color(&self) -> [u8; 3] {
        mix(
            self.look.surface(),
            self.accent(),
            if self.style.color.is_some() { 58 } else { 12 },
        )
    }

    pub fn title_ink(&self) -> [u8; 3] {
        contrast(mix(
            self.body_color(),
            self.title_color(),
            u16::from(self.title_opacity),
        ))
    }

    pub fn vertical_title(&self) -> bool {
        matches!(self.compact, Some(Edge::Left | Edge::Right))
    }

    fn tab_range(&self, width: u32) -> (usize, usize, u32) {
        let room = width.saturating_sub(px(82, self.dpi));
        let count = ((room / px(98, self.dpi)).max(1) as usize).min(self.tabs.len());
        let start = (self.active / count) * count;
        let pitch = (room / count as u32).min(px(136, self.dpi));
        (start, (start + count).min(self.tabs.len()), pitch)
    }

    fn item_top(&self) -> u32 {
        px(HEADER + 6, self.dpi)
    }

    fn row_height(&self) -> u32 {
        let height = if self.look.compact_items { 24 } else { 30 };
        px(height, self.dpi).max(self.look.text_px(14, self.dpi) + px(4, self.dpi))
    }

    fn item_grid(&self, width: u32) -> ItemGrid {
        let p = |d| px(d, self.dpi);
        match self.style.item_view {
            ItemView::Grid => ItemGrid::new(
                width,
                p(9),
                p(if self.look.compact_items { 75 } else { 89 }),
                p(if self.look.compact_items { 63 } else { 74 })
                    .max(p(45) + self.look.text_px(14, self.dpi)),
            ),
            ItemView::List => ItemGrid::new(width, p(8), u32::MAX, self.row_height()),
        }
    }

    pub fn hit(&self, b: Bounds, x: i32, y: i32) -> Hit {
        if x < 0 || y < 0 {
            return Hit::Body;
        }
        let (x, y) = (x as u32, y as u32);
        if self.compact.is_some() {
            return Hit::Title;
        }
        let grip = px(16, self.dpi);
        if x >= b.width.saturating_sub(grip) && y >= b.height.saturating_sub(grip) {
            return Hit::Resize;
        }
        if y < px(HEADER, self.dpi) {
            if x >= b.width.saturating_sub(px(32, self.dpi)) {
                return Hit::Menu;
            }
            if self.tabs.len() > 1 {
                if x >= b.width.saturating_sub(px(57, self.dpi)) {
                    return Hit::Tabs;
                }
                let (start, end, pitch) = self.tab_range(b.width);
                if let Some(offset) = x.checked_sub(px(25, self.dpi))
                    && let Some(column) = offset.checked_div(pitch)
                    && start + (column as usize) < end
                {
                    return Hit::Tab(start + column as usize);
                }
            }
            return Hit::Title;
        }
        let grid = self.item_grid(b.width);
        if let Some(index) = grid.at(x, y, self.item_top()) {
            let item = self.scroll * grid.columns as usize + index;
            if item < self.paths.len() {
                return Hit::Item(item);
            }
        }
        Hit::Body
    }

    pub fn max_scroll(&self, bounds: Bounds) -> usize {
        self.item_grid(bounds.width).max_scroll(
            self.paths.len(),
            bounds.height.saturating_sub(self.item_top()),
        )
    }
}

pub fn client(hwnd: HWND) -> Bounds {
    let mut r = RECT::default();
    // SAFETY: hwnd is owned by this UI thread and r is writable for this call.
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    bounds(r)
}

fn mix(a: [u8; 3], b: [u8; 3], percent: u16) -> [u8; 3] {
    std::array::from_fn(|i| {
        ((u16::from(a[i]) * (100 - percent) + u16::from(b[i]) * percent) / 100) as u8
    })
}

fn contrast(rgb: [u8; 3]) -> [u8; 3] {
    let [red, green, blue] = rgb.map(u16::from);
    if red * 21 + green * 72 + blue * 7 > 14300 {
        [17, 22, 32]
    } else {
        [247, 249, 253]
    }
}

fn block(x: u32, y: u32, w: u32, h: u32) -> Bounds {
    Bounds {
        x: x as i32,
        y: y as i32,
        width: w,
        height: h,
    }
}

pub fn fill(dc: HDC, area: Bounds, rgb: [u8; 3]) {
    // SAFETY: dc is live during painting; the temporary GDI brush is deleted after FillRect.
    unsafe {
        let brush = CreateSolidBrush(color(rgb));
        if !brush.is_invalid() {
            FillRect(dc, &rect(area), brush);
            let _ = DeleteObject(brush.into());
        }
    }
}

struct Text<'a> {
    dc: HDC,
    look: &'a Look,
    dpi: u32,
}

impl Text<'_> {
    fn draw(&self, area: Bounds, value: &str, rgb: [u8; 3], bold: bool) {
        self.draw_aligned(area, value, rgb, bold, DT_LEFT);
    }

    fn draw_aligned(
        &self,
        area: Bounds,
        value: &str,
        rgb: [u8; 3],
        bold: bool,
        align: DRAW_TEXT_FORMAT,
    ) {
        self.with_font(rgb, bold, 0, || {
            let mut r = rect(area);
            let mut text: Vec<u16> = value.encode_utf16().collect();
            // SAFETY: This draw uses a writable rectangle and a length-bounded UTF-16 slice.
            unsafe {
                DrawTextW(
                    self.dc,
                    &mut text,
                    &mut r,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
                );
            }
        });
    }

    fn vertical(&self, area: Bounds, value: &str, rgb: [u8; 3]) {
        self.with_font(rgb, true, 2700, || {
            let content: Vec<_> = value
                .chars()
                .take((area.height / px(8, self.dpi)).saturating_sub(2) as usize)
                .collect::<String>()
                .encode_utf16()
                .collect();
            // SAFETY: This draw uses a length-bounded UTF-16 slice and the active paint DC.
            unsafe {
                let _ = TextOutW(
                    self.dc,
                    area.width as i32 - px(8, self.dpi) as i32,
                    px(31, self.dpi) as i32,
                    &content,
                );
            }
        });
    }

    fn with_font(&self, rgb: [u8; 3], bold: bool, rotation: i32, draw: impl FnOnce()) {
        let font = wide(&self.look.font);
        let size = self.look.text_px(14, self.dpi);
        // SAFETY: The face name is null-terminated. Objects selected into the DC are restored
        // before the temporary font is destroyed, even when creation fails.
        unsafe {
            let handle = CreateFontW(
                -(size as i32),
                0,
                rotation,
                rotation,
                if bold { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                DEFAULT_PITCH.0.into(),
                PCWSTR(font.as_ptr()),
            );
            let previous = if handle.is_invalid() {
                None
            } else {
                Some(SelectObject(self.dc, handle.into()))
            };
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, color(rgb));
            draw();
            if let Some(previous) = previous {
                SelectObject(self.dc, previous);
                let _ = DeleteObject(handle.into());
            }
        }
    }
}

pub fn paint_fence(dc: HDC, b: Bounds, scene: &Scene) {
    if b.width == 0 || b.height == 0 {
        return;
    }
    let p = |d| px(d, scene.dpi);
    let row_height = scene.row_height();
    let text = Text {
        dc,
        look: &scene.look,
        dpi: scene.dpi,
    };
    let selected = &scene.tabs[scene.active];
    let accent = scene.accent();
    let body = scene.body_color();
    let (header, ink, rail) = if scene.layered {
        // Render a grayscale coverage mask so title text and icons retain their own opacity.
        ([0, 0, 0], [255, 255, 255], [255, 255, 255])
    } else {
        (
            mix(body, scene.title_color(), u16::from(scene.title_opacity)),
            scene.title_ink(),
            accent,
        )
    };
    if scene.vertical_title() {
        fill(dc, b, header);
        icons::draw_preset(dc, block(p(9), p(8), p(18), p(18)), selected.icon, ink);
        text.vertical(b, &selected.title, ink);
        return;
    }
    let heading = p(HEADER).min(b.height);
    fill(dc, b, if scene.backdrop { GLASS_KEY } else { body });
    fill(dc, block(0, 0, b.width, heading), header);
    fill(dc, block(0, 0, p(2), heading), rail);
    if scene.tabs.len() == 1 || scene.compact.is_some() {
        icons::draw_preset(
            dc,
            block(p(11), heading.saturating_sub(p(17)) / 2, p(17), p(17)),
            selected.icon,
            ink,
        );
        text.draw(
            block(p(36), 0, b.width.saturating_sub(p(69)), heading),
            &selected.title,
            ink,
            true,
        );
    }
    if scene.compact.is_some() {
        text.draw_aligned(
            block(b.width.saturating_sub(p(27)), 0, p(21), heading),
            "⌄",
            ink,
            true,
            DT_CENTER,
        );
        return;
    }
    text.draw(
        block(b.width.saturating_sub(p(27)), 0, p(24), heading),
        "⋯",
        ink,
        true,
    );

    if scene.tabs.len() > 1 {
        let (start, end, pitch) = scene.tab_range(b.width);
        text.draw_aligned(block(p(4), 0, p(17), heading), "⠿", ink, false, DT_CENTER);
        for (index, tab) in scene.tabs[start..end].iter().enumerate() {
            let x = p(25) + index as u32 * pitch;
            if start + index == scene.active {
                fill(
                    dc,
                    block(
                        x + p(4),
                        heading.saturating_sub(p(3)),
                        pitch.saturating_sub(p(8)),
                        p(2),
                    ),
                    rail,
                );
            }
            icons::draw_preset(
                dc,
                block(x + p(4), heading.saturating_sub(p(14)) / 2, p(14), p(14)),
                tab.icon,
                ink,
            );
            text.draw(
                block(x + p(23), 0, pitch.saturating_sub(p(25)), heading),
                &tab.title,
                ink,
                start + index == scene.active,
            );
        }
        text.draw_aligned(
            block(b.width.saturating_sub(p(57)), 0, p(25), heading),
            "⌄",
            ink,
            true,
            DT_CENTER,
        );
    }

    if scene.paths.is_empty() || scene.note.is_some() {
        let hint = scene.note.as_deref().unwrap_or(if scene.folder {
            "This folder is empty"
        } else {
            "Drop files or folders here"
        });
        text.draw(
            block(
                p(17),
                scene.item_top(),
                b.width.saturating_sub(p(34)),
                row_height,
            ),
            hint,
            scene.look.muted(),
            false,
        );
    } else {
        let grid = scene.item_grid(b.width);
        let start = scene.scroll * grid.columns as usize;
        for (index, path) in scene.paths.iter().skip(start).enumerate() {
            let tile = grid.cell(index, scene.item_top());
            if tile.y >= b.height as i32 {
                break;
            }
            let label = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            let (x, y) = (tile.x as u32, tile.y as u32);
            if scene.style.item_view == ItemView::Grid {
                let size = p(if scene.look.compact_items { 32 } else { 38 }).min(tile.width);
                let icon = block(x + (tile.width - size) / 2, y + p(5), size, size);
                icons::draw_file(dc, icon, path, scene.look.text());
                let name = block(
                    x + p(3),
                    y + size + p(7),
                    tile.width.saturating_sub(p(6)),
                    scene.look.text_px(16, scene.dpi),
                );
                text.draw_aligned(name, &label, scene.look.text(), false, DT_CENTER);
            } else {
                if scene.backdrop || index % 2 == 1 {
                    fill(
                        dc,
                        tile,
                        if index % 2 == 0 {
                            body
                        } else {
                            mix(body, accent, 7)
                        },
                    );
                }
                icons::draw_file(
                    dc,
                    block(x + p(6), y + (row_height - p(18)) / 2, p(18), p(18)),
                    path,
                    scene.look.text(),
                );
                text.draw(
                    block(x + p(31), y, tile.width.saturating_sub(p(39)), row_height),
                    &label,
                    scene.look.text(),
                    false,
                );
            }
        }
    }
    let resize = p(17);
    icons::draw_grip(
        dc,
        block(
            b.width.saturating_sub(resize),
            b.height.saturating_sub(resize),
            resize,
            resize,
        ),
        scene.look.muted(),
    );
    fill(
        dc,
        block(0, b.height - 1, b.width, 1),
        mix(body, scene.look.border(), 30),
    );
}

pub fn paint(hwnd: HWND, draw: impl FnOnce(HDC, Bounds)) {
    let mut state = PAINTSTRUCT::default();
    // SAFETY: The paint struct lives until its paired EndPaint and the DC is used only in draw.
    unsafe {
        let dc = BeginPaint(hwnd, &mut state);
        if !dc.is_invalid() {
            draw(dc, client(hwnd));
        }
        let _ = EndPaint(hwnd, &state);
    }
}

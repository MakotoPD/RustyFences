use super::{
    icons,
    selection::Selection,
    system::{FileDetails, Look, bounds, color, px, rect, wide},
    typography,
};
use rustyfences::layout::{Alignment, Bounds, Icon, ItemView, Style};
use rustyfences::placement::{
    Edge, ItemGrid, ItemSection, Scrollbar, SectionedGrid, tab_rects, tab_slot,
};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows::core::PCWSTR;

pub const HEADER: u32 = 36;
pub const GLASS_KEY: [u8; 3] = [1, 254, 1];

#[derive(Clone, Debug)]
pub struct Tab {
    pub id: String,
    pub title: String,
    pub title_width: u32,
    pub icon: Icon,
    pub image: Option<PathBuf>,
    pub custom_picture: bool,
    pub drop_mode: Option<DropMode>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DropMode {
    Reference,
    Portal { folder: PathBuf, allow_move: bool },
}

#[derive(Clone)]
pub struct Portal {
    pub path: PathBuf,
    pub back: bool,
    pub forward: bool,
    pub up: bool,
}

impl Portal {
    fn buttons(&self, dpi: u32) -> [(Bounds, Hit, Edge, bool); 3] {
        let p = |value| px(value, dpi);
        [
            (6, Hit::Back, Edge::Left, self.back),
            (32, Hit::Forward, Edge::Right, self.forward),
            (58, Hit::Up, Edge::Top, self.up),
        ]
        .map(|(x, hit, direction, enabled)| {
            (
                block(p(x), p(HEADER), p(24), p(30)),
                hit,
                direction,
                enabled,
            )
        })
    }
}

#[derive(Clone)]
pub enum Widget {
    Note(String),
    Script(String),
    Clock { time: String, date: String },
}

#[derive(Clone)]
pub struct Scene {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub paths: Vec<PathBuf>,
    pub scroll: Cell<ScrollFrame>,
    pub(super) selection: Rc<RefCell<Selection>>,
    pub folder: bool,
    pub portal: Option<Portal>,
    pub widget: Option<Widget>,
    pub query: String,
    pub details: Vec<FileDetails>,
    pub hidden_files: HashSet<PathBuf>,
    pub directories: HashSet<PathBuf>,
    pub sections: Vec<ItemSection>,
    pub locked: bool,
    pub fence_selected: bool,
    pub note: Option<String>,
    pub style: Style,
    pub look: Look,
    pub tab_look: Option<Look>,
    pub backdrop: bool,
    pub glass: bool,
    pub layered: bool,
    pub title_opacity: u8,
    pub show_names: bool,
    pub full: Option<Bounds>,
    pub compact: Option<Edge>,
    pub title_hot: bool,
    pub title_reveal: Cell<u8>,
    pub(super) pill_shift: Cell<Option<PillShift>>,
    pub can_pin: bool,
    pub dpi: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PillShift {
    from: Bounds,
    to: Bounds,
    width: u32,
    phase: u8,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct ScrollFrame {
    pub offset: u32,
    pub visible: bool,
    pub opacity: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Title,
    Sort,
    Roll,
    Tabs,
    Tab(usize),
    Back,
    Forward,
    Up,
    PortalBar,
    Note(usize),
    Item(usize),
    Scrollbar,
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
        self.body_color()
    }

    pub fn title_ink(&self) -> [u8; 3] {
        contrast(self.title_color())
    }

    fn title_hover_color(&self) -> [u8; 3] {
        let base = if self.look.dark() { 24 } else { 82 };
        mix(
            self.title_color(),
            [255; 3],
            (base * u16::from(self.title_opacity) / 100) * u16::from(self.highlight_strength())
                / 255,
        )
    }

    pub fn highlight_strength(&self) -> u8 {
        if self.fence_selected || self.compact.is_some() {
            255
        } else {
            eased_opacity(self.title_reveal.get())
        }
    }

    pub fn vertical_title(&self) -> bool {
        matches!(self.compact, Some(Edge::Left | Edge::Right))
    }

    fn tab_range(&self, width: u32) -> (usize, Vec<(f32, f32)>) {
        let room = width.saturating_sub(px(84, self.dpi));
        let count = ((room / px(68, self.dpi)).max(1) as usize).min(self.tabs.len());
        let start = (self.active / count) * count;
        let end = (start + count).min(self.tabs.len());
        let natural: Vec<_> = self.tabs[start..end]
            .iter()
            .map(|tab| {
                let padding = if tab.image.is_some() { 42 } else { 22 };
                tab.title_width
                    .saturating_add(px(padding, self.dpi))
                    .clamp(px(54, self.dpi), px(178, self.dpi)) as f32
            })
            .collect();
        (
            start,
            tab_rects(
                &natural,
                px(10, self.dpi) as f32,
                px(4, self.dpi) as f32,
                room as f32,
            ),
        )
    }

    fn tab_caption(&self, x: u32, pitch: u32, icon: bool) -> Bounds {
        let p = |n| px(n, self.dpi);
        let inset = p(if icon { 29 } else { 11 });
        block(x + inset, 0, pitch.saturating_sub(inset + p(11)), p(HEADER))
    }

    pub fn title_look(&self) -> &Look {
        self.tab_look.as_ref().unwrap_or(&self.look)
    }

    pub fn title_caption(&self, width: u32) -> Bounds {
        let p = |n| px(n, self.dpi);
        let icon = self.tabs[self.active].image.is_some();
        if self.tabs.len() > 1 && self.compact.is_none() {
            let (start, slots) = self.tab_range(width);
            let (x, pitch) = slots[self.active - start];
            self.tab_caption(x.round() as u32, pitch.round() as u32, icon)
        } else {
            let inset = p(if icon { 36 } else { 13 });
            block(inset, 0, width.saturating_sub(inset + p(76)), p(HEADER))
        }
    }

    fn tab_pill(&self, width: u32) -> Option<Bounds> {
        if self.tabs.len() < 2 || self.compact.is_some() {
            return None;
        }
        let (start, slots) = self.tab_range(width);
        let (left, pitch) = slots[self.active - start];
        let pad = px(5, self.dpi);
        Some(block(
            left.round() as u32,
            pad,
            pitch.round() as u32,
            px(HEADER, self.dpi) - pad * 2,
        ))
    }

    pub fn active_pill(&self, width: u32) -> Option<Bounds> {
        let target = self.tab_pill(width)?;
        let Some(shift) = self
            .pill_shift
            .get()
            .filter(|shift| shift.width == width && shift.to == target)
        else {
            return Some(target);
        };
        Some(super::tween(
            shift.from,
            target,
            f32::from(shift.phase) / 255.,
        ))
    }

    pub(super) fn follow_tab(&self, previous: &Self, width: u32) {
        let Some(to) = self.tab_pill(width) else {
            return;
        };
        if self.tabs[self.active].id == previous.tabs[previous.active].id {
            self.pill_shift.set(
                previous
                    .pill_shift
                    .get()
                    .filter(|shift| shift.width == width && shift.to == to),
            );
        } else if self
            .tabs
            .iter()
            .map(|tab| &tab.id)
            .eq(previous.tabs.iter().map(|tab| &tab.id))
            && self.tab_range(width).0 == previous.tab_range(width).0
            && let Some(from) = previous.active_pill(width).filter(|from| *from != to)
        {
            self.pill_shift.set(Some(PillShift {
                from,
                to,
                width,
                phase: 0,
            }));
        }
    }

    pub(super) fn advance_tab(&self, time: f32, animate: bool) -> bool {
        let Some(mut shift) = self.pill_shift.get() else {
            return false;
        };
        let next = super::fade(shift.phase, true, time, animate);
        let changed = next != shift.phase;
        shift.phase = next;
        self.pill_shift.set((next != 255).then_some(shift));
        changed
    }

    pub fn title_highlight(&self, width: u32, height: u32) -> Option<Bounds> {
        (self.highlight_strength() != 0)
            .then(|| {
                let pad = px(4, self.dpi);
                block(
                    pad,
                    pad,
                    width.saturating_sub(pad * 2),
                    height
                        .min(if self.vertical_title() {
                            height
                        } else {
                            px(HEADER, self.dpi)
                        })
                        .saturating_sub(pad * 2),
                )
            })
            .filter(|bounds| bounds.width > 0 && bounds.height > 0)
    }

    fn overflow_tabs(&self, width: u32) -> bool {
        self.tabs.len() > 1 && self.tab_range(width).1.len() < self.tabs.len()
    }

    fn roll_button(&self, bounds: Bounds) -> Bounds {
        let p = |value| px(value, self.dpi);
        if self.vertical_title() {
            let size = p(30).min(bounds.height);
            block(0, bounds.height - size, bounds.width, size)
        } else {
            let inset = p(4).min(bounds.width);
            let width = p(30).min(bounds.width - inset);
            block(
                bounds.width - inset - width,
                0,
                width,
                p(HEADER).min(bounds.height),
            )
        }
    }

    pub fn insertion_slot(&self, width: u32, x: i32) -> usize {
        if self.compact.is_some() || self.tabs.len() == 1 {
            return self.tabs.len();
        }
        let (start, rects) = self.tab_range(width);
        start + tab_slot(x as f32, &rects)
    }

    fn item_top(&self) -> u32 {
        px(
            HEADER
                + 6
                + if self.portal.is_some() || !self.query.is_empty() {
                    30
                } else {
                    0
                },
            self.dpi,
        )
    }

    fn row_height(&self) -> u32 {
        let height = if self.look.compact_items { 24 } else { 30 };
        px(height, self.dpi).max(self.look.text_px(14, self.dpi) + px(4, self.dpi))
    }

    fn details_columns(&self, width: u32) -> [u32; 3] {
        let p = |value| px(value, self.dpi);
        if self.style.item_view != ItemView::Details || width <= p(145) {
            return [0; 3];
        }
        let widths = self
            .style
            .detail_columns()
            .map(|value| p(u32::from(value.min(220))));
        let desired = widths.iter().sum::<u32>();
        let limit = self
            .style
            .details_width
            .map_or(width / 2, |percent| {
                width.saturating_mul(u32::from(percent.clamp(20, 72))) / 100
            })
            .min(width.saturating_sub(p(114)));
        if desired > limit {
            return widths.map(|value| (value * limit / desired).max(u32::from(value > 0)));
        }
        widths
    }

    fn grid_pitch(&self, icon: u32) -> u32 {
        if let Some(gap) = self.style.icon_gap {
            return px(icon + u32::from(gap.clamp(8, 72)), self.dpi);
        }
        px(
            (icon + 23).max(if self.look.compact_items { 75 } else { 89 }),
            self.dpi,
        )
    }

    fn icon_size(&self) -> u32 {
        self.style
            .icon_size
            .map(u32::from)
            .unwrap_or(if self.look.compact_items { 40 } else { 48 })
            .clamp(24, 96)
    }

    fn grid_label_height(&self) -> u32 {
        self.look.text_px(17, self.dpi) * self.style.grid_label_lines.count()
    }

    fn item_grid(&self, width: u32) -> ItemGrid {
        let p = |d| px(d, self.dpi);
        let icon = self.icon_size();
        match self.style.item_view {
            ItemView::Grid => {
                let grid = ItemGrid::new(
                    width,
                    p(9),
                    self.grid_pitch(icon),
                    if self.show_names {
                        p(if self.look.compact_items { 63 } else { 74 })
                            .max(p(icon + 10) + self.grid_label_height())
                    } else {
                        p(icon + 10)
                    },
                );
                self.style.grid_columns.map_or(grid, |columns| {
                    grid.limit_columns(width, u32::from(columns))
                })
            }
            ItemView::List | ItemView::Details => {
                ItemGrid::new(width, p(8), u32::MAX, self.row_height())
            }
        }
    }

    fn sectioned(&self, width: u32) -> SectionedGrid<'_> {
        SectionedGrid {
            grid: self.item_grid(width),
            count: self.paths.len(),
            sections: &self.sections,
            header: self.row_height(),
        }
    }

    pub fn snap_to_cells(&self, mut bounds: Bounds) -> Bounds {
        if self.widget.is_some() {
            return bounds;
        }
        let grid = self.item_grid(bounds.width);
        let round = |value: u32, fixed: u32, pitch: u32| {
            let steps = ((value.saturating_sub(fixed) + pitch / 2) / pitch).max(1);
            fixed + steps * pitch
        };
        if self.style.item_view == ItemView::Grid {
            bounds.width = round(
                bounds.width,
                grid.inset * 2,
                self.grid_pitch(self.icon_size()),
            );
        }
        bounds.height = round(
            bounds.height,
            self.item_top() + px(4, self.dpi),
            grid.height,
        );
        bounds
    }

    pub fn hit(&self, b: Bounds, x: i32, y: i32) -> Hit {
        if !b.contains(x, y) {
            return Hit::Body;
        }
        let (x, y) = (x as u32, y as u32);
        let roll_hit = self.roll_button(b).contains(x as i32, y as i32);
        if self.compact.is_some() {
            if roll_hit {
                return Hit::Roll;
            }
            return Hit::Title;
        }
        let grip = px(16, self.dpi);
        if !self.locked && x >= b.width.saturating_sub(grip) && y >= b.height.saturating_sub(grip) {
            return Hit::Resize;
        }
        if y < px(HEADER, self.dpi) {
            if self.title_hot {
                if roll_hit {
                    return Hit::Roll;
                }
                if self.widget.is_none() && x >= b.width.saturating_sub(px(57, self.dpi)) {
                    return Hit::Sort;
                }
                if self.overflow_tabs(b.width) && x >= b.width.saturating_sub(px(81, self.dpi)) {
                    return Hit::Tabs;
                }
            }
            if self.tabs.len() > 1 {
                let (start, rects) = self.tab_range(b.width);
                if let Some(i) = rects
                    .iter()
                    .position(|&(left, w)| (x as f32) >= left && (x as f32) < left + w)
                {
                    return Hit::Tab(start + i);
                }
            }
            return Hit::Title;
        }
        if y < self.item_top()
            && let Some(portal) = &self.portal
        {
            return portal
                .buttons(self.dpi)
                .into_iter()
                .find(|(area, _, _, enabled)| *enabled && area.contains(x as i32, y as i32))
                .map_or(Hit::PortalBar, |(_, hit, _, _)| hit);
        }
        if !self.viewport(b).contains(x as i32, y as i32) {
            return Hit::Body;
        }
        if self
            .scrollbar(b)
            .is_some_and(|bar| bar.track.contains(x as i32, y as i32))
        {
            return Hit::Scrollbar;
        }
        let y = y.saturating_add(self.scroll_offset(b));
        if matches!(self.widget, Some(Widget::Note(_))) {
            return Hit::Note(((y - self.item_top()) / self.row_height()) as usize);
        }
        if let Some(index) = self.sectioned(b.width).at(x, y, self.item_top()) {
            return Hit::Item(index);
        }
        Hit::Body
    }

    pub(super) fn viewport(&self, bounds: Bounds) -> Bounds {
        let top = self.item_top();
        block(
            0,
            top,
            bounds.width,
            bounds.height.saturating_sub(top + px(4, self.dpi)),
        )
    }

    fn content_height(&self, width: u32) -> u32 {
        match &self.widget {
            Some(Widget::Note(text) | Widget::Script(text)) => u32::try_from(text.lines().count())
                .unwrap_or(u32::MAX)
                .saturating_mul(self.row_height()),
            Some(Widget::Clock { .. }) => 0,
            None if self.note.is_some() => 0,
            None => self.sectioned(width).content_height(),
        }
    }

    pub fn max_scroll(&self, bounds: Bounds) -> u32 {
        self.content_height(bounds.width)
            .saturating_sub(self.viewport(bounds).height)
    }

    fn scroll_offset(&self, bounds: Bounds) -> u32 {
        self.scroll.get().offset.min(self.max_scroll(bounds))
    }

    pub(super) fn selected_paths(&self) -> Vec<PathBuf> {
        let selection = self.selection.borrow();
        self.paths
            .iter()
            .filter(|path| selection.files.contains(*path))
            .cloned()
            .collect()
    }

    pub(super) fn cursor_grid(&self, bounds: Bounds) -> (usize, usize) {
        let grid = self.item_grid(bounds.width);
        let columns = grid.columns as usize;
        (
            columns,
            (self.viewport(bounds).height / grid.height).max(1) as usize * columns,
        )
    }

    pub(super) fn item_scroll_delta(&self, bounds: Bounds, index: usize) -> f32 {
        let Some(cell) = self.sectioned(bounds.width).cell(index, 0) else {
            return 0.;
        };
        let offset = self.scroll_offset(bounds) as i32;
        let page = self.viewport(bounds).height as i32;
        if cell.y < offset {
            (cell.y - offset) as f32
        } else {
            (cell.bottom() - offset - page).max(0) as f32
        }
    }

    pub(super) fn adjacent_row(&self, width: u32, current: usize, down: bool) -> usize {
        let layout = self.sectioned(width);
        let Some(start) = layout.cell(current, 0) else {
            return current;
        };
        let mut next = None;
        let mut row = None;
        for step in 1..self.paths.len() {
            let Some(index) = (if down {
                current.checked_add(step).filter(|&i| i < self.paths.len())
            } else {
                current.checked_sub(step)
            }) else {
                break;
            };
            let Some(cell) = layout.cell(index, 0) else {
                break;
            };
            if cell.y == start.y {
                continue;
            }
            if row.is_some_and(|y| y != cell.y) {
                break;
            }
            row = Some(cell.y);
            let distance = start.x.abs_diff(cell.x);
            if next.is_none_or(|(best, _)| distance < best) {
                next = Some((distance, index));
            }
        }
        next.map_or(current, |(_, index)| index)
    }

    pub(super) fn keyboard_menu_point(&self, bounds: Bounds) -> (i32, i32) {
        let selection = self.selection.borrow();
        let index = selection
            .focus
            .as_ref()
            .and_then(|path| self.paths.iter().position(|item| item == path))
            .or_else(|| {
                self.paths
                    .iter()
                    .position(|path| selection.files.contains(path))
            });
        let viewport = self.viewport(bounds);
        if let Some(area) = index.and_then(|index| {
            self.sectioned(bounds.width)
                .cell(index, viewport.y - self.scroll_offset(bounds) as i32)
        }) && area.bottom() > viewport.y
            && area.y < viewport.bottom()
        {
            return (area.x + px(5, self.dpi) as i32, area.y.max(viewport.y) + 1);
        }
        (px(15, self.dpi) as i32, px(12, self.dpi) as i32)
    }

    pub(super) fn band_paths(
        &self,
        bounds: Bounds,
        band: Bounds,
    ) -> impl Iterator<Item = PathBuf> + '_ {
        let viewport = self.viewport(bounds);
        let top = viewport.y - self.scroll_offset(bounds) as i32;
        self.sectioned(bounds.width)
            .visible(viewport, top)
            .filter(move |(_, cell)| cell.overlaps(band, 0))
            .map(|(index, _)| self.paths[index].clone())
    }

    pub fn wheel_distance(&self, bounds: Bounds, delta: i16) -> f32 {
        let page = self.viewport(bounds).height as f32;
        let row = if self.widget.is_some() {
            self.row_height()
        } else {
            self.item_grid(bounds.width).height
        } as f32;
        -f32::from(delta) / 120. * (3. * row).min(0.9 * page)
    }

    pub fn scrollbar(&self, bounds: Bounds) -> Option<Scrollbar> {
        if self.compact.is_some() {
            return None;
        }
        let p = |value| px(value, self.dpi);
        let viewport = self.viewport(bounds);
        let track = block(
            bounds.width.saturating_sub(p(11)),
            viewport.y as u32,
            p(9),
            viewport.height.saturating_sub(p(14)),
        );
        Scrollbar::new(
            track,
            viewport.height,
            self.content_height(bounds.width),
            self.scroll.get().offset,
            p(23),
        )
    }

    pub fn fit_height(&self, width: u32) -> u32 {
        let grid = self.item_grid(width);
        let height = match &self.widget {
            Some(Widget::Note(text) | Widget::Script(text)) => {
                text.lines().count().max(1) as u32 * self.row_height()
            }
            Some(Widget::Clock { .. }) => px(92, self.dpi),
            None => self.sectioned(width).content_height().max(grid.height),
        };
        self.item_top()
            .saturating_add(height)
            .saturating_add(px(10, self.dpi))
    }

    pub fn drop_tab(&self, bounds: Bounds, x: i32, y: i32) -> Option<(&str, &DropMode)> {
        if !bounds.contains(x, y) {
            return None;
        }
        let index = match self.hit(bounds, x, y) {
            Hit::Tab(index) => index,
            _ => self.active,
        };
        let tab = self.tabs.get(index)?;
        let mode = tab.drop_mode.as_ref()?;
        // A collapsed title identifies the active group, but it does not show a portal's destination.
        if self.compact.is_some() && !matches!(mode, DropMode::Reference) {
            return None;
        }
        Some((tab.id.as_str(), mode))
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

fn eased_opacity(opacity: u8) -> u8 {
    let t = f32::from(opacity) / 255.;
    (255. * t * t * (3. - 2. * t)).round() as u8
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

fn fill_pill(dc: HDC, area: Bounds, rgb: [u8; 3]) {
    fill_rounded(dc, area, area.height.min(area.width), rgb);
}

fn fill_rounded(dc: HDC, area: Bounds, diameter: u32, rgb: [u8; 3]) {
    // SAFETY: The brush and region belong to this paint call and are deleted after use.
    unsafe {
        let brush = CreateSolidBrush(color(rgb));
        let diameter = diameter as i32;
        let region = CreateRoundRectRgn(
            area.x,
            area.y,
            area.right(),
            area.bottom(),
            diameter,
            diameter,
        );
        if !region.is_invalid() && !brush.is_invalid() {
            let _ = FillRgn(dc, region, brush);
        }
        let _ = DeleteObject(region.into());
        let _ = DeleteObject(brush.into());
    }
}

struct Clip {
    dc: HDC,
    saved: i32,
}

impl Clip {
    fn new(dc: HDC, area: Bounds) -> Self {
        // SAFETY: The DC is active for this paint call. The guard restores the previous clip.
        let saved = unsafe {
            let saved = SaveDC(dc);
            if saved != 0 {
                IntersectClipRect(dc, area.x, area.y, area.right(), area.bottom());
            }
            saved
        };
        Self { dc, saved }
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        if self.saved != 0 {
            // SAFETY: The paint DC outlives this guard, and this index came from SaveDC.
            unsafe {
                let _ = RestoreDC(self.dc, self.saved);
            }
        }
    }
}

// Two rounded strokes sampled at pixel centers so the control is independent of the UI font.
fn paint_chevron(dc: HDC, area: Bounds, direction: Edge, dpi: u32, bg: [u8; 3], ink: [u8; 3]) {
    let scale = dpi as f32 / 96.;
    let cx = area.x as f32 + area.width as f32 / 2.;
    let cy = area.y as f32 + area.height as f32 / 2.;
    let reach = (7. * scale).ceil() as i32;
    let (left, apex, right) = (
        (-5. * scale, -2.5 * scale),
        (0., 2.5 * scale),
        (5. * scale, -2.5 * scale),
    );
    let distance = |x: f32, y: f32, (ax, ay): (f32, f32), (bx, by): (f32, f32)| {
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        (x - ax - t * dx).hypot(y - ay - t * dy)
    };
    for y in (cy as i32 - reach).max(area.y)..(cy as i32 + reach).min(area.bottom()) {
        for x in (cx as i32 - reach).max(area.x)..(cx as i32 + reach).min(area.right()) {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let (dx, dy) = match direction {
                Edge::Bottom => (dx, dy),
                Edge::Top => (dx, -dy),
                Edge::Right => (dy, dx),
                Edge::Left => (dy, -dx),
            };
            let coverage = (0.78 * scale + 0.5
                - distance(dx, dy, left, apex).min(distance(dx, dy, apex, right)))
            .clamp(0., 1.);
            if coverage > 0. {
                // SAFETY: The paint DC is live, and the pixel is inside the control's bounds.
                unsafe {
                    let _ = SetPixelV(
                        dc,
                        x,
                        y,
                        color(mix(bg, ink, (coverage * 100.).round() as u16)),
                    );
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Text<'a> {
    dc: HDC,
    look: &'a Look,
    dpi: u32,
    canvas: Option<&'a typography::Canvas>,
    mask_ink: Option<[u8; 3]>,
    clip: Option<Bounds>,
}

impl Text<'_> {
    fn soft(&self, area: Bounds, value: &str, rgb: [u8; 3], style: TextStyle) -> bool {
        self.canvas.is_some_and(|canvas| {
            let (color, opacity) = self.mask_ink.map_or((rgb, 255), |ink| (ink, rgb[0]));
            canvas.draw(typography::Label {
                area,
                text: value,
                family: &self.look.font,
                size: self.look.text_px(14, self.dpi),
                color,
                opacity,
                bold: style.bold,
                align: style.align,
                multiline: style.multiline,
                clip: self.clip,
                rotated: style.rotated,
            })
        })
    }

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
        // An empty Vec has no readable text pointer. Some Win32 text paths still
        // inspect the buffer when its reported length is zero.
        if value.is_empty() || area.width == 0 || area.height == 0 {
            return;
        }
        if self.soft(
            area,
            value,
            rgb,
            TextStyle {
                bold,
                align,
                ..TextStyle::default()
            },
        ) {
            return;
        }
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

    fn file_name(&self, area: Bounds, value: &str, rgb: [u8; 3], align: DRAW_TEXT_FORMAT) {
        if value.is_empty() || area.width == 0 || area.height == 0 {
            return;
        }
        if self.soft(
            area,
            value,
            rgb,
            TextStyle {
                align,
                multiline: true,
                ..TextStyle::default()
            },
        ) {
            return;
        }
        self.with_font(rgb, false, 0, || {
            let mut r = rect(area);
            let mut text: Vec<u16> = value.encode_utf16().collect();
            // SAFETY: DrawTextW uses this writable rectangle and length-bounded text.
            unsafe {
                DrawTextW(
                    self.dc,
                    &mut text,
                    &mut r,
                    align | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
            }
        });
    }

    fn vertical(&self, area: Bounds, value: &str, rgb: [u8; 3], has_icon: bool) {
        let start = px(if has_icon { 31 } else { 12 }, self.dpi);
        let room = area.height.saturating_sub(start + px(56, self.dpi));
        if self.soft(
            block(start, 0, room, area.width),
            value,
            rgb,
            TextStyle {
                bold: true,
                rotated: true,
                ..TextStyle::default()
            },
        ) {
            return;
        }
        self.with_font(rgb, true, 2700, || {
            let content: Vec<_> = value
                .chars()
                .take((area.height.saturating_sub(px(68, self.dpi)) / px(8, self.dpi)) as usize)
                .collect::<String>()
                .encode_utf16()
                .collect();
            if content.is_empty() {
                return;
            }
            // SAFETY: This draw uses a length-bounded UTF-16 slice and the active paint DC.
            unsafe {
                let _ = TextOutW(
                    self.dc,
                    area.width as i32 - px(8, self.dpi) as i32,
                    start as i32,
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

#[derive(Default)]
struct TextStyle {
    bold: bool,
    align: DRAW_TEXT_FORMAT,
    multiline: bool,
    rotated: bool,
}

fn align(value: Alignment) -> DRAW_TEXT_FORMAT {
    match value {
        Alignment::Left => DT_LEFT,
        Alignment::Center => DT_CENTER,
        Alignment::Right => DT_RIGHT,
    }
}

pub fn paint_fence(
    dc: HDC,
    label_mask: Option<HDC>,
    canvas: Option<&typography::Canvas>,
    b: Bounds,
    scene: &Scene,
) -> icons::Layer {
    let mut images = icons::Layer::default();
    if b.width == 0 || b.height == 0 {
        return images;
    }
    let p = |d| px(d, scene.dpi);
    let row_height = scene.row_height();
    let text = Text {
        dc,
        look: scene.title_look(),
        dpi: scene.dpi,
        canvas,
        mask_ink: scene.layered.then(|| scene.title_ink()),
        clip: None,
    };
    let labels = Text {
        dc: label_mask.unwrap_or(dc),
        look: &scene.look,
        mask_ink: label_mask.map(|_| {
            if scene.paths.is_empty() || scene.note.is_some() {
                scene.look.muted()
            } else {
                scene.look.text()
            }
        }),
        ..text
    };
    let label_color = if label_mask.is_some() {
        [255; 3]
    } else {
        scene.look.text()
    };
    let selected = &scene.tabs[scene.active];
    let accent = scene.accent();
    let body = scene.body_color();
    let (header, ink) = if scene.layered {
        // Render a grayscale coverage mask so title text and icons retain their own opacity.
        ([0, 0, 0], [255, 255, 255])
    } else {
        (scene.title_color(), scene.title_ink())
    };
    let chevron_bg = if scene.layered {
        header
    } else {
        scene.title_hover_color()
    };
    let chevron_ink = mix(chevron_bg, ink, if scene.title_hot { 91 } else { 75 });
    if scene.vertical_title() {
        fill(dc, b, header);
        if !scene.layered
            && let Some(highlight) = scene.title_highlight(b.width, b.height)
        {
            fill_pill(dc, highlight, scene.title_hover_color());
        }
        if let Some(path) = &selected.image {
            images.add(
                block(p(9), p(8), p(18), p(18)),
                path,
                selected.custom_picture,
            );
        }
        text.vertical(b, &selected.title, ink, selected.image.is_some());
        text.draw_aligned(
            block(0, b.height.saturating_sub(p(47)), b.width, p(18)),
            &scene.paths.len().to_string(),
            ink,
            false,
            DT_CENTER,
        );
        let direction = if scene.compact == Some(Edge::Left) {
            Edge::Right
        } else {
            Edge::Left
        };
        paint_chevron(
            dc,
            scene.roll_button(b),
            direction,
            scene.dpi,
            chevron_bg,
            chevron_ink,
        );
        return images;
    }
    let heading = p(HEADER).min(b.height);
    fill(dc, b, if scene.backdrop { GLASS_KEY } else { body });
    fill(dc, block(0, 0, b.width, heading), header);
    if !scene.layered
        && let Some(highlight) = scene.title_highlight(b.width, heading)
    {
        fill_pill(dc, highlight, scene.title_hover_color());
    }
    if scene.tabs.len() == 1 || scene.compact.is_some() {
        if let Some(path) = &selected.image {
            images.add(
                block(p(11), heading.saturating_sub(p(18)) / 2, p(18), p(18)),
                path,
                selected.custom_picture,
            );
        }
        text.draw_aligned(
            scene.title_caption(b.width),
            &selected.title,
            ink,
            true,
            align(scene.style.title_align.unwrap_or(Alignment::Left)),
        );
    }
    if scene.compact.is_some() {
        text.draw_aligned(
            block(b.width.saturating_sub(p(68)), 0, p(34), heading),
            &scene.paths.len().to_string(),
            ink,
            false,
            DT_CENTER,
        );
        paint_chevron(
            dc,
            scene.roll_button(b),
            Edge::Bottom,
            scene.dpi,
            chevron_bg,
            chevron_ink,
        );
        return images;
    }
    let reveal = u16::from(eased_opacity(scene.title_reveal.get()));
    if reveal > 0 {
        let control_ink = mix(chevron_bg, ink, 91 * reveal / 255);
        let direction = if scene.can_pin {
            Edge::Bottom
        } else {
            Edge::Top
        };
        paint_chevron(
            dc,
            scene.roll_button(b),
            direction,
            scene.dpi,
            chevron_bg,
            control_ink,
        );
        if scene.widget.is_none() {
            let left = b.width.saturating_sub(p(51));
            let top = heading.saturating_sub(p(9)) / 2;
            for row in [0, 4, 8] {
                fill(
                    dc,
                    block(left, top + p(row), p(2), p(1).max(1)),
                    control_ink,
                );
                fill(
                    dc,
                    block(left + p(4), top + p(row), p(8), p(1).max(1)),
                    control_ink,
                );
            }
        }
        if scene.overflow_tabs(b.width) {
            text.draw_aligned(
                block(b.width.saturating_sub(p(81)), 0, p(24), heading),
                "⋯",
                control_ink,
                false,
                DT_CENTER,
            );
        }
    }

    if scene.tabs.len() > 1 {
        let (start, slots) = scene.tab_range(b.width);
        if !scene.layered
            && let Some(pill) = scene.active_pill(b.width)
        {
            fill_pill(
                dc,
                pill,
                mix(header, [255; 3], if scene.look.dark() { 19 } else { 70 }),
            );
        }
        for (index, (left, width)) in slots.into_iter().enumerate() {
            let tab = &scene.tabs[start + index];
            let (x, pitch) = (left.round() as u32, width.round() as u32);
            if let Some(path) = &tab.image {
                images.add(
                    block(x + p(9), heading.saturating_sub(p(16)) / 2, p(16), p(16)),
                    path,
                    tab.custom_picture,
                );
            }
            text.draw_aligned(
                scene.tab_caption(x, pitch, tab.image.is_some()),
                &tab.title,
                ink,
                false,
                DT_CENTER,
            );
        }
    }

    if let Some(portal) = &scene.portal {
        let background = if label_mask.is_some() { [0; 3] } else { body };
        for (area, _, direction, enabled) in portal.buttons(scene.dpi) {
            paint_chevron(
                labels.dc,
                area,
                direction,
                scene.dpi,
                background,
                mix(background, label_color, if enabled { 94 } else { 40 }),
            );
        }
        let location = portal
            .path
            .file_name()
            .unwrap_or(portal.path.as_os_str())
            .to_string_lossy();
        let line = if scene.query.is_empty() {
            location.into_owned()
        } else {
            format!("{location} · {}", scene.query)
        };
        labels.draw(
            block(p(86), heading, b.width.saturating_sub(p(91)), p(30)),
            &line,
            label_color,
            false,
        );
    } else if !scene.query.is_empty() {
        labels.draw(
            block(p(12), heading, b.width.saturating_sub(p(24)), p(30)),
            &scene.query,
            label_color,
            false,
        );
    }
    let viewport = scene.viewport(b);
    let offset = scene.scroll_offset(b);
    let labels = Text {
        clip: Some(viewport),
        ..labels
    };
    let raster_clip = Clip::new(dc, viewport);
    let label_clip = label_mask.map(|mask| Clip::new(mask, viewport));
    images.clip_to(viewport);
    if let Some(widget) = &scene.widget {
        let top = scene.item_top();
        match widget {
            Widget::Note(value) | Widget::Script(value) => {
                if value.is_empty() && matches!(widget, Widget::Note(_)) {
                    labels.draw(
                        block(p(12), top, b.width.saturating_sub(p(24)), row_height),
                        "Double-click to edit the note",
                        label_color,
                        false,
                    );
                }
                let leading = (offset % row_height) as i32;
                for (i, line) in value
                    .lines()
                    .skip((offset / row_height) as usize)
                    .enumerate()
                {
                    let y = top as i32 + (i as u32 * row_height) as i32 - leading;
                    if y >= viewport.bottom() {
                        break;
                    }
                    let line = if let Some(task) = line.strip_prefix("[ ]") {
                        format!("□ {task}")
                    } else if let Some(task) = line.strip_prefix("[x]") {
                        format!("✓ {task}")
                    } else {
                        line.into()
                    };
                    labels.draw(
                        Bounds {
                            y,
                            ..block(p(12), 0, b.width.saturating_sub(p(24)), row_height)
                        },
                        &line,
                        label_color,
                        false,
                    );
                }
            }
            Widget::Clock { time, date } => {
                let mut clock_look = scene.look.clone();
                clock_look.text_percent = 175;
                let large = Text {
                    look: &clock_look,
                    ..labels
                };
                large.draw_aligned(
                    block(0, top, b.width, p(47)),
                    time,
                    label_color,
                    true,
                    DT_CENTER,
                );
                labels.draw_aligned(
                    block(0, top + p(49), b.width, p(25)),
                    date,
                    label_color,
                    false,
                    DT_CENTER,
                );
            }
        }
    } else if scene.paths.is_empty() || scene.note.is_some() {
        let hint = scene.note.as_deref().unwrap_or(if scene.folder {
            "This folder is empty"
        } else {
            "Drop files or folders here"
        });
        labels.draw(
            block(
                p(17),
                scene.item_top(),
                b.width.saturating_sub(p(34)),
                row_height,
            ),
            hint,
            if label_mask.is_some() {
                [255; 3]
            } else {
                scene.look.muted()
            },
            false,
        );
    } else {
        let grid = scene.sectioned(b.width);
        let selection = scene.selection.borrow();
        let top = viewport.y - offset as i32;
        for (header, title) in grid.headers() {
            let y = top + header as i32;
            if y + grid.header as i32 > viewport.y && y < viewport.bottom() {
                labels.draw(
                    Bounds {
                        x: p(10) as i32,
                        y,
                        width: b.width.saturating_sub(p(20)),
                        height: grid.header,
                    },
                    title,
                    label_color,
                    true,
                );
            }
        }
        for (index, tile) in grid.visible(viewport, top) {
            let path = &scene.paths[index];
            let directory = scene.directories.contains(path);
            let preview = !directory && icons::thumbnail(path);
            let hidden = scene.hidden_files.contains(path);
            let opacity = if hidden { 128 } else { 255 };
            let file_label = if !hidden {
                label_color
            } else if label_mask.is_some() {
                label_color.map(|channel| channel / 2)
            } else {
                mix(body, label_color, 50)
            };
            let label = super::paths::item_display_name(path, directory).to_string_lossy();
            let x = tile.x as u32;
            let at = |x, y, width, height| Bounds {
                y: tile.y + y as i32,
                ..block(x, 0, width, height)
            };
            let selected = selection.files.contains(path);
            let keyboard_focus =
                selection.active && selection.keyboard && selection.focus.as_ref() == Some(path);
            if selected || keyboard_focus {
                let focus_color = if selection.active {
                    accent
                } else {
                    scene.look.muted()
                };
                let border = at(
                    x + p(2),
                    p(1),
                    tile.width.saturating_sub(p(4)),
                    tile.height.saturating_sub(p(3)),
                );
                if keyboard_focus {
                    fill_rounded(dc, border, p(9), mix(body, focus_color, 55));
                }
                let inset = p(1) * u32::from(keyboard_focus);
                fill_rounded(
                    dc,
                    at(
                        border.x as u32 + inset,
                        p(1) + inset,
                        border.width.saturating_sub(inset * 2),
                        border.height.saturating_sub(inset * 2),
                    ),
                    p(8),
                    mix(
                        body,
                        focus_color,
                        if selected && selection.active { 24 } else { 12 },
                    ),
                );
            }
            if scene.style.item_view == ItemView::Grid {
                let logical_edge = match (scene.look.compact_items, preview) {
                    (true, false) => 32,
                    (false, false) => 38,
                    (true, true) => 40,
                    (false, true) => 48,
                };
                let logical_edge = scene
                    .style
                    .icon_size
                    .map(u32::from)
                    .unwrap_or(logical_edge)
                    .clamp(24, 96);
                let size = p(logical_edge).min(tile.width);
                let icon = at(x + (tile.width - size) / 2, p(5), size, size);
                images.add_item(icon, path, preview, directory, opacity);
                let name = at(
                    x + p(3),
                    size + p(7),
                    tile.width.saturating_sub(p(6)),
                    scene.grid_label_height(),
                );
                if scene.show_names {
                    labels.file_name(
                        name,
                        &label,
                        file_label,
                        align(scene.style.label_align.unwrap_or(Alignment::Center)),
                    );
                }
            } else {
                let alternate = !index.is_multiple_of(2);
                if !scene.glass && !selected && !keyboard_focus && (scene.backdrop || alternate) {
                    fill(
                        dc,
                        tile,
                        if alternate {
                            mix(body, accent, 7)
                        } else {
                            body
                        },
                    );
                }
                images.add_item(
                    at(x + p(6), (row_height - p(18)) / 2, p(18), p(18)),
                    path,
                    preview,
                    directory,
                    opacity,
                );
                if scene.show_names {
                    let widths = scene.details_columns(tile.width);
                    let details_width = widths.iter().sum::<u32>();
                    labels.draw(
                        at(
                            x + p(31),
                            0,
                            tile.width.saturating_sub(p(39) + details_width),
                            row_height,
                        ),
                        &label,
                        file_label,
                        false,
                    );
                    if details_width > 0
                        && let Some(details) = scene.details.get(index)
                    {
                        let mut column = x + tile.width - details_width;
                        for (width, value) in
                            widths
                                .into_iter()
                                .zip([&details.date, &details.kind, &details.size])
                        {
                            if width > p(6) {
                                labels.draw(
                                    at(column, 0, width - p(6), row_height),
                                    value,
                                    file_label,
                                    false,
                                );
                            }
                            column += width;
                        }
                    }
                }
            }
        }
        if let Some(band) = selection.marquee {
            let thickness = p(1);
            fill(
                dc,
                Bounds {
                    height: thickness,
                    ..band
                },
                accent,
            );
            fill(
                dc,
                Bounds {
                    y: band.bottom().saturating_sub_unsigned(thickness),
                    height: thickness,
                    ..band
                },
                accent,
            );
            fill(
                dc,
                Bounds {
                    width: thickness,
                    ..band
                },
                accent,
            );
            fill(
                dc,
                Bounds {
                    x: band.right().saturating_sub_unsigned(thickness),
                    width: thickness,
                    ..band
                },
                accent,
            );
        }
    }
    drop(label_clip);
    drop(raster_clip);
    let scroll_opacity = u16::from(eased_opacity(scene.scroll.get().opacity));
    if scroll_opacity > 0
        && let Some(bar) = scene.scrollbar(b)
    {
        let width = p(4).min(bar.thumb.width);
        let thumb = Bounds {
            x: bar.thumb.right() - (width + p(1)) as i32,
            width,
            ..bar.thumb
        };
        let thumb_ink = if label_mask.is_some() {
            [(88 * scroll_opacity / 255) as u8; 3]
        } else {
            mix(
                body,
                scene.look.muted(),
                (if scene.look.dark() { 38 } else { 42 }) * scroll_opacity / 255,
            )
        };
        fill_pill(labels.dc, thumb, thumb_ink);
    }
    images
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

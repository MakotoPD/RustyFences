use super::{
    super::{
        locale::Locale,
        system::{self, Look},
    },
    surface,
};
use gpui::*;
use rf_ui::{
    FluentBuilder, Icon, IconName as I, h_flex,
    input::{Input, InputEvent, InputState},
    title_bar,
    tokens::{self, BORDER, icon, radius, space, typography},
    v_flex,
};
use rustyfences::layout::{
    Alignment, Appearance, GridLabelLines, Interaction, ItemView, Material, SortOrder, Style, Theme,
};
use rustyfences::organize::name_matches;
use std::{collections::BTreeSet, path::PathBuf, sync::mpsc::Sender, time::Duration};
use windows::Win32::Foundation::HWND;

const THEMES: [(Theme, &str); 4] = [
    (Theme::Host, "Follow RustyFiles"),
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
    (Theme::Black, "Black"),
];
const MATERIALS: [(Material, &str); 6] = [
    (Material::Host, "Follow RustyFiles"),
    (Material::LiquidGlass, "Liquid Glass"),
    (Material::Blur, "Acrylic"),
    (Material::Glass, "Mica"),
    (Material::MicaAlt, "Mica Alt"),
    (Material::Solid, "Solid"),
];
const DENSITY: [(Option<bool>, &str); 3] = [
    (None, "Follow RustyFiles"),
    (Some(false), "Standard"),
    (Some(true), "Compact"),
];
const MOTION: [(Option<bool>, &str); 3] = [
    (None, "Follow RustyFiles"),
    (Some(true), "On"),
    (Some(false), "Off"),
];
const NAMES: [(bool, &str); 2] = [(false, "Show"), (true, "Hide")];
#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Language,
    Theme,
    Material,
    Menus,
    Items,
    Motion,
    Names,
    QuickHide,
    SingleClickFiles,
    MarqueeSelection,
    AlwaysShowScrollbars,
    HoverPeek,
    TypeToFilter,
    Fence,
    FenceView,
    FenceNames,
    FenceIcons,
    FenceSort,
    FenceReverse,
    FenceGroupDate,
    FenceFoldersFirst,
    FenceTargets,
    FenceAutoHeight,
    FenceHideEmpty,
    PortalCopy,
    PortalMove,
    PortalRecycle,
    FenceTextSize,
    FenceTitleAlign,
    FenceLabelAlign,
    FenceLabelLines,
    FenceIconSpacing,
    FenceColumns,
    DetailsWidth,
    DetailsColumn(DetailsColumn),
    TabHover,
    RollSpeed,
    HoverOpenDelay,
    HoverCloseDelay,
    DoubleClickRoll,
    PushExpanded,
    FileTooltips,
    ShowHiddenFiles,
    HostDesktopIcons,
    DesktopFileAttributes,
    SnapEdges,
    SnapFences,
    SnapCenter,
    SnapCells,
    SnapAllowOverlap,
    SnapGuides,
}

#[derive(Clone, Copy, PartialEq)]
enum DetailsColumn {
    Date,
    Kind,
    Size,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Appearance,
    Glass,
    Snapping,
    Interaction,
    Desktop,
    Fences,
    Layouts,
    About,
}

impl Page {
    const ALL: [Self; 8] = [
        Self::Appearance,
        Self::Glass,
        Self::Snapping,
        Self::Interaction,
        Self::Desktop,
        Self::Fences,
        Self::Layouts,
        Self::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Glass => "Liquid Glass",
            Self::Snapping => "Snapping",
            Self::Interaction => "Interaction",
            Self::Desktop => "Desktop",
            Self::Fences => "Fences",
            Self::Layouts => "Layouts and backups",
            Self::About => "About",
        }
    }

    fn has_reset(self) -> bool {
        !matches!(self, Self::Layouts | Self::About)
    }

    fn entries(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Appearance => &[
                ("Language", "translation locale language interface"),
                ("Theme", "light dark black follow RustyFiles"),
                ("Window material", "glass acrylic mica solid backdrop"),
                ("Accent color", "colour tint"),
                ("Interface font", "typeface"),
                ("Text size", "font scale"),
                ("Title bar opacity", "transparency"),
                ("File names", "labels show hide"),
                ("Context menu density", "popup compact spacing"),
                ("Item density", "icons compact spacing"),
                ("Animations", "motion transitions"),
            ],
            Self::Glass => &[
                ("Frost", "blur"),
                ("Tint", "color"),
                ("Refraction", "distortion"),
                ("Saturation", "color intensity"),
                ("Surface strength", "opacity transparency"),
            ],
            Self::Snapping => &[
                ("Monitor edges", "dock screen border"),
                ("Neighboring fences", "align panels"),
                ("Monitor center lines", "align screen centre"),
                ("Resize to whole rows and columns", "icon grid cells"),
                (
                    "Allow fences to overlap",
                    "separate intersecting windows clearance",
                ),
                ("Snap distance", "tolerance"),
                ("Show alignment guides", "lines docking placement"),
                ("Gap between fences", "spacing"),
            ],
            Self::Interaction => &[
                ("Open files", "single double click launch"),
                ("Drag a rectangle to select files", "marquee multiselect"),
                ("Show scrollbars", "thumb mouse wheel trackpad"),
                ("Preview rolled-up fences on hover", "peek dock expand"),
                ("Type to filter files", "search by typing"),
                ("Switch tabs on hover", "mouse tab preview"),
                ("Roll animation speed", "opening closing duration"),
                ("Hover preview delay", "wait open"),
                ("Hover close delay", "wait collapse"),
                ("Double-click titles to roll up", "toggle collapse"),
                ("Push fences below a preview", "open roll overlap"),
                ("Show file tooltips", "hover full file name path"),
            ],
            Self::Desktop => &[
                (
                    "Hide fences with a desktop double-click",
                    "quick hide desktop",
                ),
                (
                    "Show hidden files",
                    "file attributes half opacity hidden folders",
                ),
                (
                    "Hide grouped RustyFiles desktop icons",
                    "hide desktop icons duplicated by fences",
                ),
                (
                    "Hide grouped desktop files using Windows attributes",
                    "hidden attribute standard desktop icons Explorer RustyFiles",
                ),
            ],
            Self::Fences => &[
                ("Fence", "tab group"),
                ("Edit multiple fences", "batch all override selection"),
                ("View", "grid list details"),
                ("File names", "labels show hide"),
                ("Icon size", "tiles thumbnails"),
                ("Sort by", "name type size date"),
                ("Reverse order", "sort descending"),
                ("Group by date", "headers modification date sections"),
                ("Folders first", "sort directories files"),
                ("Fit height automatically", "auto size rows"),
                ("Hide when empty", "auto visibility"),
                ("Fence text size", "interface scale font"),
                ("Title alignment", "left center right"),
                ("File name alignment", "left center right"),
                ("Grid label lines", "file name wrap rows long labels"),
                ("Grid icon spacing", "gap columns"),
                ("Maximum grid columns", "tiles width limit"),
                ("Details area width", "size date metadata"),
                ("Date modified column", "details width hide"),
                ("Type column", "details width hide extension"),
                ("Size column", "details width hide bytes"),
                ("Fence font", "typeface"),
                ("Fence color", "accent tint"),
                ("Title icon", "picture image"),
                (
                    "Copy dropped files into this folder",
                    "portal drag drop copy",
                ),
                ("Allow Shift-drag to move files", "portal move files"),
                ("Enable Move to Recycle Bin", "portal deletion trash"),
            ],
            Self::Layouts => &[
                ("Manage sorting rules…", "organize automation"),
                ("Save snapshot…", "backup layout"),
                ("Restore snapshot…", "undo recover layout"),
                ("Save display profile…", "monitor configuration"),
                ("Restore display profile…", "monitor configuration recover"),
                ("Export configuration…", "settings backup json"),
                ("Import configuration…", "settings restore json"),
            ],
            Self::About => &[
                ("Version", "RustyFences program"),
                ("Creator", "MakotoPD author developer makoto.com.pl"),
                ("Source code", "GitHub repository"),
                ("License", "GNU Affero General Public License AGPL"),
                ("Run introduction", "welcome onboarding setup preview"),
            ],
        }
    }
}

const LAYOUT_TOOLS: [SettingsTool; 7] = [
    SettingsTool::Rules,
    SettingsTool::SaveSnapshot,
    SettingsTool::RestoreSnapshot,
    SettingsTool::SaveDisplays,
    SettingsTool::RestoreDisplays,
    SettingsTool::Export,
    SettingsTool::Import,
];

const ON_OFF: [(bool, &str); 2] = [(false, "Off"), (true, "On")];
const FENCE_VIEWS: [(ItemView, &str); 3] = [
    (ItemView::Grid, "Icons"),
    (ItemView::List, "List"),
    (ItemView::Details, "Details"),
];
const FENCE_NAMES: [(Option<bool>, &str); 3] = [
    (None, "Follow add-on"),
    (Some(true), "Show"),
    (Some(false), "Hide"),
];
const FENCE_ICONS: [(Option<u16>, &str); 6] = [
    (None, "Follow item density"),
    (Some(24), "24 px"),
    (Some(32), "32 px"),
    (Some(48), "48 px"),
    (Some(64), "64 px"),
    (Some(96), "96 px"),
];
const FENCE_SORT: [(SortOrder, &str); 5] = [
    (SortOrder::Manual, "Default order"),
    (SortOrder::Name, "Name"),
    (SortOrder::Type, "Type"),
    (SortOrder::Size, "Size"),
    (SortOrder::Date, "Date"),
];
const ROLL_SPEED: [(u16, &str); 3] = [(180, "Fast"), (280, "Standard"), (440, "Gentle")];
const HOVER_DELAY: [(u16, &str); 7] = [
    (0, "Immediately"),
    (80, "80 ms"),
    (140, "140 ms"),
    (210, "210 ms"),
    (330, "330 ms"),
    (500, "500 ms"),
    (750, "750 ms"),
];
const FENCE_TEXT: [(Option<u16>, &str); 5] = [
    (None, "Follow add-on"),
    (Some(85), "85%"),
    (Some(100), "100%"),
    (Some(125), "125%"),
    (Some(150), "150%"),
];
const FENCE_ALIGN: [(Option<Alignment>, &str); 4] = [
    (None, "Default"),
    (Some(Alignment::Left), "Left"),
    (Some(Alignment::Center), "Center"),
    (Some(Alignment::Right), "Right"),
];
const GRID_LABEL_LINES: [(GridLabelLines, &str); 2] =
    [(GridLabelLines::Two, "2"), (GridLabelLines::Three, "3")];
const FENCE_SPACING: [(Option<u16>, &str); 4] = [
    (None, "Follow item density"),
    (Some(20), "Compact"),
    (Some(34), "Standard"),
    (Some(50), "Wide"),
];
const FENCE_COLUMNS: [(Option<u8>, &str); 9] = [
    (None, "Automatic"),
    (Some(1), "1"),
    (Some(2), "2"),
    (Some(3), "3"),
    (Some(4), "4"),
    (Some(5), "5"),
    (Some(6), "6"),
    (Some(7), "7"),
    (Some(8), "8"),
];
const DETAILS_WIDTH: [(Option<u8>, &str); 4] = [
    (None, "Automatic"),
    (Some(30), "30%"),
    (Some(45), "45%"),
    (Some(60), "60%"),
];
const COLUMN_WIDTHS: [(u16, &str); 5] = [
    (0, "Hidden"),
    (64, "64 px"),
    (96, "96 px"),
    (128, "128 px"),
    (160, "160 px"),
];

#[derive(Clone, PartialEq, Eq)]
pub struct FenceOptions {
    pub id: String,
    pub title: String,
    pub style: Style,
    pub title_icon: Option<PathBuf>,
    pub font: Option<String>,
    pub portal: bool,
}

pub struct SettingsResult {
    pub previous_appearance: Appearance,
    pub appearance: Appearance,
    pub fences: Vec<(FenceOptions, FenceOptions)>,
}

pub enum SettingsEvent {
    Apply(Box<SettingsResult>),
    Tool(SettingsTool),
    Welcome(Option<super::welcome::Selection>),
}

#[derive(Clone, Copy)]
pub enum SettingsTool {
    Rules,
    SaveSnapshot,
    RestoreSnapshot,
    SaveDisplays,
    RestoreDisplays,
    Import,
    Export,
    OrganizeDesktop,
}

macro_rules! changed {
    ($base:expr, $draft:expr, $live:expr; $($field:ident),+ $(,)?) => {
        $(merge_field(&$base.$field, &$draft.$field, &mut $live.$field);)+
    };
}

fn merge_field<T: PartialEq + Clone>(base: &T, draft: &T, live: &mut T) {
    if base != draft {
        live.clone_from(draft);
    }
}

impl SettingsResult {
    pub fn merge_appearance(&self, mut live: Appearance) -> Appearance {
        merge_appearance(&self.previous_appearance, &self.appearance, &mut live);
        live
    }
}

fn merge_appearance(base: &Appearance, draft: &Appearance, live: &mut Appearance) {
    changed!(base, draft, live; material, title_opacity, theme, language, accent, font, text_percent, glass,
        compact_menus, compact_items, animations, hide_file_names, desktop_double_click);
    changed!(base.snapping, draft.snapping, live.snapping; monitor_edges, other_fences,
        center_lines, resize_cells, allow_overlap, guide_lines, distance, gap);
    changed!(base.interaction, draft.interaction, live.interaction; single_click_files,
        marquee_selection, always_show_scrollbars, hover_peek, type_to_filter, switch_tabs_on_hover,
        roll_duration, hover_open_delay, hover_close_delay, double_click_roll, push_expanded,
        file_tooltips, show_hidden_files, hide_grouped_desktop_icons, hide_grouped_desktop_files);
}

impl FenceOptions {
    pub fn merge(
        &self,
        base: &Self,
        style: &mut Style,
        icon: &mut Option<PathBuf>,
        font: &mut Option<String>,
        portal: bool,
    ) {
        changed!(base.style, self.style, style; auto_title_icon, color, item_view, show_names,
            icon_size, reverse, folders_first, auto_height, hide_empty, text_percent, title_align,
            label_align, grid_label_lines, icon_gap, grid_columns, details_width, details_columns);
        if (base.style.sort, base.style.group_by_date)
            != (self.style.sort, self.style.group_by_date)
        {
            (style.sort, style.group_by_date) = (self.style.sort, self.style.group_by_date);
        }
        if portal {
            changed!(base.style, self.style, style; portal_copy_drop, portal_move_drop, portal_recycle);
        }
        if base.title_icon != self.title_icon {
            icon.clone_from(&self.title_icon);
        }
        if base.font != self.font {
            font.clone_from(&self.font);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Slider {
    Opacity,
    Text,
    Frost,
    Tint,
    Refraction,
    Saturation,
    Surface,
    SnapDistance,
    SnapGap,
}

struct SettingsWindow(WindowHandle<SettingsView>);
impl Global for SettingsWindow {}

pub fn show(
    app: &mut App,
    draft: Appearance,
    host: Look,
    available: bool,
    fences: Vec<FenceOptions>,
    current: Option<String>,
    reply: Sender<SettingsEvent>,
) {
    if let Some(handle) = app.try_global::<SettingsWindow>().map(|window| window.0)
        && handle
            .update(app, |view, window, cx| {
                view.rebase(
                    &draft,
                    (&host, available),
                    &fences,
                    current.as_deref(),
                    window,
                    cx,
                );
                window.activate_window();
            })
            .is_ok()
    {
        return;
    }
    let selected = current
        .as_ref()
        .and_then(|id| fences.iter().position(|fence| &fence.id == id));
    let look = host.resolved(&draft);
    let locale = look.locale();
    surface::apply_controls(app, &look);
    let fallback = surface::window_background(&look, draft.material);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(880.), px(690.)),
            app,
        ))),
        is_resizable: true,
        window_min_size: Some(size(px(680.), px(440.))),
        window_background: fallback,
        ..title_bar::window_options()
    };
    let shown = app.open_window_sync(options, move |window, cx| {
        let hwnd = surface::hwnd(window);
        window.set_window_title(locale.text("RustyFences Settings"));
        surface::style(hwnd, look.dark(), false);
        let glass = (look.material(draft.material) == Material::LiquidGlass)
            .then(|| surface::Glass::start(hwnd, look.dark()))
            .flatten();
        cx.new(|cx| {
            let watch = glass.is_some().then(|| watch_glass(window, cx));
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            let search =
                cx.new(|cx| InputState::new(window, cx).placeholder(locale.text("Find a setting")));
            let search_events = cx.subscribe_in(
                &search,
                window,
                |view: &mut SettingsView, _, event, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => {
                        if !view.search.read(cx).value().trim().is_empty()
                            && let Some((page, index, _)) = view.matches(cx).next()
                        {
                            view.open_setting(page, index, window, cx);
                        }
                    }
                    _ => {}
                },
            );
            SettingsView {
                host,
                original_appearance: draft.clone(),
                draft,
                available,
                reply,
                page: if selected.is_some() {
                    Page::Fences
                } else {
                    Page::Appearance
                },
                original_fences: fences.clone(),
                fences,
                selected: selected.unwrap_or(0),
                targets: BTreeSet::new(),
                expanded: None,
                glass,
                fallback,
                focus,
                scroll: ScrollHandle::new(),
                search,
                _search_events: search_events,
                _watch: watch,
            }
        })
    });
    if let Ok(handle) = shown {
        app.set_global(SettingsWindow(handle));
    }
}

fn watch_glass(window: &mut Window, cx: &mut Context<SettingsView>) -> Task<()> {
    cx.spawn_in(window, async move |view, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            if !view
                .update_in(cx, |view, window, cx| {
                    let Some(glass) = view.glass.as_mut() else {
                        return false;
                    };
                    let before = glass.ready();
                    let next = glass.poll(window, view.fallback);
                    if before != glass.ready() {
                        cx.notify();
                    }
                    next && !glass.ready()
                })
                .unwrap_or(false)
            {
                break;
            }
        }
    })
}

struct SettingsView {
    host: Look,
    original_appearance: Appearance,
    draft: Appearance,
    available: bool,
    reply: Sender<SettingsEvent>,
    original_fences: Vec<FenceOptions>,
    fences: Vec<FenceOptions>,
    selected: usize,
    targets: BTreeSet<usize>,
    page: Page,
    expanded: Option<Choice>,
    glass: Option<surface::Glass>,
    fallback: WindowBackgroundAppearance,
    focus: FocusHandle,
    scroll: ScrollHandle,
    search: Entity<InputState>,
    _search_events: Subscription,
    _watch: Option<Task<()>>,
}

impl SettingsView {
    fn rebase(
        &mut self,
        appearance: &Appearance,
        profile: (&Look, bool),
        fences: &[FenceOptions],
        target: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .fences
            .get(self.selected)
            .map(|fence| fence.id.as_str());
        let selected = target
            .or(current)
            .and_then(|id| fences.iter().position(|fence| fence.id == id));
        let targets = fences
            .iter()
            .enumerate()
            .filter_map(|(index, fence)| {
                self.targets
                    .iter()
                    .any(|&old| self.fences[old].id == fence.id)
                    .then_some(index)
            })
            .collect();
        let mut next = fences.to_vec();
        for fence in &mut next {
            if let Some(index) = self.fences.iter().position(|old| old.id == fence.id) {
                self.fences[index].merge(
                    &self.original_fences[index],
                    &mut fence.style,
                    &mut fence.title_icon,
                    &mut fence.font,
                    fence.portal,
                );
            }
        }
        let mut rebased = appearance.clone();
        merge_appearance(&self.original_appearance, &self.draft, &mut rebased);
        self.original_appearance.clone_from(appearance);
        self.draft = rebased;
        self.host.clone_from(profile.0);
        self.available = profile.1;
        self.original_fences = fences.to_vec();
        self.fences = next;
        self.selected = selected.unwrap_or(0);
        self.targets = targets;
        if target.is_some() && selected.is_some() {
            self.page = Page::Fences;
            self.expanded = None;
            self.scroll.set_offset(Point::default());
        } else if self.fences.is_empty() && self.page == Page::Fences {
            self.page = Page::Appearance;
        }
        self.update_look(window, cx);
    }

    fn edit_fences(&mut self, mut edit: impl FnMut(&mut FenceOptions)) {
        if self.targets.is_empty() {
            edit(&mut self.fences[self.selected]);
        } else {
            for &index in &self.targets {
                edit(&mut self.fences[index]);
            }
        }
    }

    fn update_look(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let look = self.host.resolved(&self.draft);
        surface::apply_controls(cx, &look);
        surface::style(surface::hwnd(w), look.dark(), false);
        self.fallback = surface::window_background(&look, self.draft.material);
        if look.material(self.draft.material) != Material::LiquidGlass {
            self._watch = None;
            self.glass = None;
            w.set_background_appearance(self.fallback);
        } else if self.glass.is_none() {
            w.set_background_appearance(self.fallback);
            self.glass = surface::Glass::start(surface::hwnd(w), look.dark());
            self._watch = self.glass.is_some().then(|| watch_glass(w, cx));
        }
        cx.notify();
    }

    fn matches(&self, cx: &App) -> impl Iterator<Item = (Page, usize, &'static str)> + use<> {
        let query = self.search.read(cx).value();
        let has_fences = !self.fences.is_empty();
        let has_portal = self.fences.iter().any(|fence| fence.portal);
        let locale = self.locale();
        Page::ALL
            .into_iter()
            .filter(move |page| *page != Page::Fences || has_fences)
            .flat_map(move |page| {
                let query = query.clone();
                page.entries()
                    .iter()
                    .enumerate()
                    .filter_map(move |(i, (name, terms))| {
                        if page == Page::Fences
                            && i >= Page::Fences.entries().len() - 3
                            && !has_portal
                        {
                            return None;
                        }
                        let label = locale.text(name);
                        name_matches(
                            &format!(
                                "{} {} {label} {name} {terms}",
                                locale.text(page.title()),
                                page.title()
                            ),
                            &query,
                        )
                        .then_some((page, i, label))
                    })
            })
    }

    fn open_setting(
        &mut self,
        page: Page,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.page = page;
        if page == Page::Fences
            && index >= Page::Fences.entries().len() - 3
            && !self.fences[self.selected].portal
            && let Some(index) = self.fences.iter().position(|fence| fence.portal)
        {
            self.selected = index;
        }
        self.expanded = None;
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.focus.focus(window, cx);
        self.scroll.set_offset(Point::default());
        self.scroll
            .scroll_to_item(index + if page.has_reset() { 3 } else { 2 });
        cx.notify();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        if self.original_appearance == self.draft && self.original_fences == self.fences {
            return;
        }
        let sent = self
            .reply
            .send(SettingsEvent::Apply(Box::new(SettingsResult {
                previous_appearance: self.original_appearance.clone(),
                appearance: self.draft.clone(),
                fences: self
                    .original_fences
                    .iter()
                    .cloned()
                    .zip(self.fences.iter().cloned())
                    .collect(),
            })));
        if sent.is_ok() {
            self.original_appearance.clone_from(&self.draft);
            self.original_fences.clone_from(&self.fences);
            cx.notify();
        }
    }

    fn swatches(
        &self,
        fence: bool,
        p: surface::Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let current = if fence {
            self.fences[self.selected].style.color
        } else {
            self.draft.accent
        };
        let locale = self.locale();
        h_flex()
            .gap_1()
            .children(system::COLOR_PRESETS.into_iter().enumerate().map(
                move |(index, (rgb, name))| {
                    let selected = current == Some(rgb);
                    let [r, g, b] = rgb;
                    let color = gpui::rgb(u32::from_be_bytes([0, r, g, b]));
                    let name = locale.text(name);
                    h_flex()
                        .id((
                            if fence {
                                "fence-color-preset"
                            } else {
                                "accent-preset"
                            },
                            index,
                        ))
                        .role(Role::Button)
                        .aria_label(name)
                        .tooltip(move |_, cx| rf_ui::tooltip::text(name, cx))
                        .size(px(25.))
                        .items_center()
                        .justify_center()
                        .rounded(radius::SMALL)
                        .border(BORDER)
                        .border_color(if selected { p.text } else { p.border })
                        .bg(color)
                        .cursor_pointer()
                        .hover(|style| style.border_color(p.text))
                        .children(selected.then(|| {
                            let ink = if u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b) > 1400 {
                                gpui::black()
                            } else {
                                gpui::white()
                            };
                            Icon::new(I::Check).size(icon::SM).text_color(ink)
                        }))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            if fence {
                                view.edit_fences(|fence| fence.style.color = Some(rgb));
                                cx.notify();
                            } else {
                                view.draft.accent = Some(rgb);
                                view.update_look(window, cx);
                            }
                        }))
                },
            ))
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = Appearance {
            title_opacity: self.draft.title_opacity,
            language: self.draft.language.take(),
            hide_file_names: self.draft.hide_file_names,
            desktop_double_click: self.draft.desktop_double_click,
            snapping: self.draft.snapping,
            interaction: self.draft.interaction,
            ..Appearance::default()
        };
        self.expanded = None;
        self.update_look(window, cx);
    }

    fn locale(&self) -> Locale {
        self.draft
            .language
            .as_deref()
            .map_or_else(|| self.host.locale(), Locale::select)
    }

    fn values(&self, which: Choice) -> Vec<(String, bool)> {
        fn names<T: PartialEq>(choices: &[(T, &str)], current: T) -> Vec<(String, bool)> {
            choices
                .iter()
                .map(|(value, label)| (label.to_string(), *value == current))
                .collect()
        }
        match which {
            Choice::Language => {
                let selected = self
                    .draft
                    .language
                    .as_deref()
                    .map(|tag| Locale::select(tag).code());
                std::iter::once(("Follow RustyFiles".into(), selected.is_none()))
                    .chain(
                        Locale::choices().map(|(tag, name)| (name.into(), selected == Some(tag))),
                    )
                    .collect()
            }
            Choice::Theme => names(&THEMES, self.draft.theme),
            Choice::Material => names(&MATERIALS, self.draft.material),
            Choice::Menus => names(&DENSITY, self.draft.compact_menus),
            Choice::Items => names(&DENSITY, self.draft.compact_items),
            Choice::Motion => names(&MOTION, self.draft.animations),
            Choice::Names => names(&NAMES, self.draft.hide_file_names),
            Choice::QuickHide => names(&ON_OFF, self.draft.desktop_double_click),
            Choice::SingleClickFiles => names(
                &[(false, "Double-click"), (true, "Single click")],
                self.draft.interaction.single_click_files,
            ),
            Choice::MarqueeSelection => names(&ON_OFF, self.draft.interaction.marquee_selection),
            Choice::AlwaysShowScrollbars => names(
                &[(false, "On hover"), (true, "Always")],
                self.draft.interaction.always_show_scrollbars,
            ),
            Choice::HoverPeek => names(&ON_OFF, self.draft.interaction.hover_peek),
            Choice::TypeToFilter => names(&ON_OFF, self.draft.interaction.type_to_filter),
            Choice::Fence => self
                .fences
                .iter()
                .enumerate()
                .map(|(i, fence)| (fence.title.clone(), self.selected == i))
                .collect(),
            Choice::FenceTargets => {
                std::iter::once(("All fences".into(), self.targets.len() == self.fences.len()))
                    .chain(
                        self.fences
                            .iter()
                            .enumerate()
                            .map(|(i, fence)| (fence.title.clone(), self.targets.contains(&i))),
                    )
                    .collect()
            }
            Choice::FenceView => names(&FENCE_VIEWS, self.fences[self.selected].style.item_view),
            Choice::FenceNames => names(&FENCE_NAMES, self.fences[self.selected].style.show_names),
            Choice::FenceIcons => {
                let size = self.fences[self.selected].style.icon_size;
                let mut options = names(&FENCE_ICONS, size);
                if let Some(size) =
                    size.filter(|size| !FENCE_ICONS.iter().any(|(value, _)| value == &Some(*size)))
                {
                    options.push((format!("{size} px"), true));
                }
                options
            }
            Choice::FenceSort => names(&FENCE_SORT, self.fences[self.selected].style.sort),
            Choice::FenceReverse => names(&ON_OFF, self.fences[self.selected].style.reverse),
            Choice::FenceGroupDate => {
                names(&ON_OFF, self.fences[self.selected].style.group_by_date)
            }
            Choice::FenceFoldersFirst => {
                names(&ON_OFF, self.fences[self.selected].style.folders_first)
            }
            Choice::FenceAutoHeight => names(&ON_OFF, self.fences[self.selected].style.auto_height),
            Choice::FenceHideEmpty => names(&ON_OFF, self.fences[self.selected].style.hide_empty),
            Choice::PortalCopy => names(&ON_OFF, self.fences[self.selected].style.portal_copy_drop),
            Choice::PortalMove => names(&ON_OFF, self.fences[self.selected].style.portal_move_drop),
            Choice::PortalRecycle => {
                names(&ON_OFF, self.fences[self.selected].style.portal_recycle)
            }
            Choice::FenceTextSize => {
                names(&FENCE_TEXT, self.fences[self.selected].style.text_percent)
            }
            Choice::FenceTitleAlign => {
                names(&FENCE_ALIGN, self.fences[self.selected].style.title_align)
            }
            Choice::FenceLabelAlign => {
                names(&FENCE_ALIGN, self.fences[self.selected].style.label_align)
            }
            Choice::FenceLabelLines => names(
                &GRID_LABEL_LINES,
                self.fences[self.selected].style.grid_label_lines,
            ),
            Choice::FenceIconSpacing => {
                names(&FENCE_SPACING, self.fences[self.selected].style.icon_gap)
            }
            Choice::FenceColumns => names(
                &FENCE_COLUMNS,
                self.fences[self.selected].style.grid_columns,
            ),
            Choice::DetailsWidth => names(
                &DETAILS_WIDTH,
                self.fences[self.selected].style.details_width,
            ),
            Choice::DetailsColumn(column) => names(
                &COLUMN_WIDTHS,
                self.fences[self.selected].style.detail_columns()[column as usize],
            ),
            Choice::TabHover => names(&ON_OFF, self.draft.interaction.switch_tabs_on_hover),
            Choice::RollSpeed => names(&ROLL_SPEED, self.draft.interaction.roll_duration),
            Choice::HoverOpenDelay => names(&HOVER_DELAY, self.draft.interaction.hover_open_delay),
            Choice::HoverCloseDelay => {
                names(&HOVER_DELAY, self.draft.interaction.hover_close_delay)
            }
            Choice::DoubleClickRoll => names(&ON_OFF, self.draft.interaction.double_click_roll),
            Choice::PushExpanded => names(&ON_OFF, self.draft.interaction.push_expanded),
            Choice::FileTooltips => names(&ON_OFF, self.draft.interaction.file_tooltips),
            Choice::ShowHiddenFiles => names(&ON_OFF, self.draft.interaction.show_hidden_files),
            Choice::HostDesktopIcons => {
                names(&ON_OFF, self.draft.interaction.hide_grouped_desktop_icons)
            }
            Choice::DesktopFileAttributes => {
                names(&ON_OFF, self.draft.interaction.hide_grouped_desktop_files)
            }
            Choice::SnapEdges => names(&ON_OFF, self.draft.snapping.monitor_edges),
            Choice::SnapFences => names(&ON_OFF, self.draft.snapping.other_fences),
            Choice::SnapCenter => names(&ON_OFF, self.draft.snapping.center_lines),
            Choice::SnapCells => names(&ON_OFF, self.draft.snapping.resize_cells),
            Choice::SnapAllowOverlap => names(&ON_OFF, self.draft.snapping.allow_overlap),
            Choice::SnapGuides => names(&ON_OFF, self.draft.snapping.guide_lines),
        }
    }

    fn choose(&mut self, which: Choice, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        match which {
            Choice::Language => {
                self.draft.language = index
                    .checked_sub(1)
                    .and_then(|index| Locale::choices().nth(index))
                    .map(|(tag, _)| tag.to_owned());
                let locale = self.locale();
                window.set_window_title(locale.text("RustyFences Settings"));
                self.search.update(cx, |input, cx| {
                    input.set_placeholder(locale.text("Find a setting"), window, cx);
                });
            }
            Choice::Theme => self.draft.theme = THEMES[index].0,
            Choice::Material => self.draft.material = MATERIALS[index].0,
            Choice::Menus => self.draft.compact_menus = DENSITY[index].0,
            Choice::Items => self.draft.compact_items = DENSITY[index].0,
            Choice::Motion => self.draft.animations = MOTION[index].0,
            Choice::Names => self.draft.hide_file_names = NAMES[index].0,
            Choice::QuickHide => self.draft.desktop_double_click = index == 1,
            Choice::SingleClickFiles => self.draft.interaction.single_click_files = index == 1,
            Choice::MarqueeSelection => self.draft.interaction.marquee_selection = index == 1,
            Choice::AlwaysShowScrollbars => {
                self.draft.interaction.always_show_scrollbars = index == 1
            }
            Choice::HoverPeek => self.draft.interaction.hover_peek = index == 1,
            Choice::TypeToFilter => self.draft.interaction.type_to_filter = index == 1,
            Choice::Fence => self.selected = index,
            Choice::FenceTargets => {
                if index == 0 {
                    if self.targets.len() == self.fences.len() {
                        self.targets.clear();
                    } else {
                        self.targets = (0..self.fences.len()).collect();
                    }
                } else if !self.targets.remove(&(index - 1)) {
                    self.targets.insert(index - 1);
                    self.selected = index - 1;
                }
                cx.notify();
                return;
            }
            Choice::FenceView => {
                self.edit_fences(|fence| fence.style.item_view = FENCE_VIEWS[index].0)
            }
            Choice::FenceNames => {
                self.edit_fences(|fence| fence.style.show_names = FENCE_NAMES[index].0);
            }
            Choice::FenceIcons => {
                if let Some((size, _)) = FENCE_ICONS.get(index) {
                    self.edit_fences(|fence| fence.style.icon_size = *size);
                }
            }
            Choice::FenceSort => {
                self.edit_fences(|fence| fence.style.set_sort(FENCE_SORT[index].0))
            }
            Choice::FenceReverse => self.edit_fences(|fence| fence.style.reverse = index == 1),
            Choice::FenceGroupDate => {
                self.edit_fences(|fence| fence.style.set_group_by_date(index == 1))
            }
            Choice::FenceFoldersFirst => {
                self.edit_fences(|fence| fence.style.folders_first = index == 1)
            }
            Choice::FenceAutoHeight => {
                self.edit_fences(|fence| fence.style.auto_height = index == 1)
            }
            Choice::FenceHideEmpty => self.edit_fences(|fence| fence.style.hide_empty = index == 1),
            Choice::PortalCopy | Choice::PortalMove | Choice::PortalRecycle => {
                self.edit_fences(|fence| {
                    if fence.portal {
                        match which {
                            Choice::PortalCopy => fence.style.portal_copy_drop = index == 1,
                            Choice::PortalMove => fence.style.portal_move_drop = index == 1,
                            Choice::PortalRecycle => fence.style.portal_recycle = index == 1,
                            _ => unreachable!(),
                        }
                    }
                })
            }
            Choice::FenceTextSize => {
                self.edit_fences(|fence| fence.style.text_percent = FENCE_TEXT[index].0)
            }
            Choice::FenceTitleAlign => {
                self.edit_fences(|fence| fence.style.title_align = FENCE_ALIGN[index].0)
            }
            Choice::FenceLabelAlign => {
                self.edit_fences(|fence| fence.style.label_align = FENCE_ALIGN[index].0)
            }
            Choice::FenceLabelLines => {
                self.edit_fences(|fence| fence.style.grid_label_lines = GRID_LABEL_LINES[index].0)
            }
            Choice::FenceIconSpacing => {
                self.edit_fences(|fence| fence.style.icon_gap = FENCE_SPACING[index].0)
            }
            Choice::FenceColumns => {
                self.edit_fences(|fence| fence.style.grid_columns = FENCE_COLUMNS[index].0)
            }
            Choice::DetailsWidth => {
                self.edit_fences(|fence| fence.style.details_width = DETAILS_WIDTH[index].0)
            }
            Choice::DetailsColumn(column) => self.edit_fences(|fence| {
                let mut widths = fence.style.detail_columns();
                widths[column as usize] = COLUMN_WIDTHS[index].0;
                fence.style.details_columns = Some(widths);
            }),
            Choice::TabHover => self.draft.interaction.switch_tabs_on_hover = index == 1,
            Choice::RollSpeed => self.draft.interaction.roll_duration = ROLL_SPEED[index].0,
            Choice::HoverOpenDelay => {
                self.draft.interaction.hover_open_delay = HOVER_DELAY[index].0
            }
            Choice::HoverCloseDelay => {
                self.draft.interaction.hover_close_delay = HOVER_DELAY[index].0
            }
            Choice::DoubleClickRoll => self.draft.interaction.double_click_roll = index == 1,
            Choice::PushExpanded => self.draft.interaction.push_expanded = index == 1,
            Choice::FileTooltips => self.draft.interaction.file_tooltips = index == 1,
            Choice::ShowHiddenFiles => self.draft.interaction.show_hidden_files = index == 1,
            Choice::HostDesktopIcons => {
                self.draft.interaction.hide_grouped_desktop_icons = index == 1
            }
            Choice::DesktopFileAttributes => {
                self.draft.interaction.hide_grouped_desktop_files = index == 1
            }
            Choice::SnapEdges => self.draft.snapping.monitor_edges = index == 1,
            Choice::SnapFences => self.draft.snapping.other_fences = index == 1,
            Choice::SnapCenter => self.draft.snapping.center_lines = index == 1,
            Choice::SnapCells => self.draft.snapping.resize_cells = index == 1,
            Choice::SnapAllowOverlap => self.draft.snapping.allow_overlap = index == 1,
            Choice::SnapGuides => self.draft.snapping.guide_lines = index == 1,
        }
        self.expanded = None;
        self.update_look(window, cx);
    }

    fn setting_choice(
        &self,
        which: Choice,
        glyph: I,
        title: &'static str,
        p: surface::Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let locale = self.locale();
        let mut values = self.values(which);
        let translated = match which {
            Choice::Fence => 0,
            Choice::FenceTargets | Choice::Language => 1,
            _ => values.len(),
        };
        for (label, _) in values.iter_mut().take(translated) {
            let localized = locale.text(label);
            if localized != label {
                *label = localized.to_owned();
            }
        }
        let selected = values
            .iter()
            .find(|(_, selected)| *selected)
            .map(|(label, _)| label.clone())
            .unwrap_or_default();
        let trigger = button(title, selected, p, false)
            .justify_between()
            .min_w(px(174.))
            .child(Icon::new(I::ChevronDown).size(icon::SM).text_color(p.muted))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.expanded = if view.expanded == Some(which) {
                    None
                } else {
                    Some(which)
                };
                cx.notify();
            }));
        let row = card(p, glyph, locale.text(title), trigger.into_any_element());
        if self.expanded != Some(which) {
            return row.into_any_element();
        }
        row.child(
            v_flex()
                .id("choice-values")
                .pb_2()
                .px_3()
                .gap_1()
                .when(which == Choice::Language, |options| {
                    options.max_h(px(240.)).overflow_y_scroll()
                })
                .children(
                    values
                        .into_iter()
                        .enumerate()
                        .map(|(index, (label, selected))| {
                            button(("choice-value", index), label, p, false)
                                .w_full()
                                .flex_shrink_0()
                                .justify_between()
                                .children(selected.then(|| {
                                    Icon::new(I::Check).size(icon::SM).text_color(p.accent)
                                }))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.choose(which, index, window, cx)
                                }))
                        }),
                ),
        )
        .into_any_element()
    }

    fn slider_value(&self, item: Slider, look: &Look) -> (u16, u16, u16) {
        let g = look.glass();
        let value = match item {
            Slider::Opacity => self.draft.title_opacity,
            Slider::Text => return (look.text_percent, 80, 175),
            Slider::SnapDistance => {
                return (self.draft.snapping.distance.clamp(1, 48) as u16, 1, 48);
            }
            Slider::SnapGap => return (self.draft.snapping.gap.min(32) as u16, 0, 32),
            Slider::Frost => g.frost,
            Slider::Tint => g.tint,
            Slider::Refraction => g.refraction,
            Slider::Saturation => g.saturation,
            Slider::Surface => g.surface,
        };
        (u16::from(value), 0, 100)
    }

    fn set_slider(&mut self, item: Slider, value: u16, cx: &mut Context<Self>) {
        let old = self.host.resolved(&self.draft).glass();
        match item {
            Slider::Opacity => self.draft.title_opacity = value as u8,
            Slider::Text => self.draft.text_percent = Some(value),
            Slider::SnapDistance => self.draft.snapping.distance = u32::from(value),
            Slider::SnapGap => self.draft.snapping.gap = u32::from(value),
            _ => {
                let g = self.draft.glass.get_or_insert(old);
                let field = match item {
                    Slider::Frost => &mut g.frost,
                    Slider::Tint => &mut g.tint,
                    Slider::Refraction => &mut g.refraction,
                    Slider::Saturation => &mut g.saturation,
                    _ => &mut g.surface,
                };
                *field = value as u8;
            }
        }
        cx.notify();
    }

    fn slider(
        &self,
        item: Slider,
        look: &Look,
        p: surface::Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (value, min, max) = self.slider_value(item, look);
        let fraction = (value - min) as f32 / (max - min) as f32;
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let capture = bounds.clone();
        let down = bounds.clone();
        let progress = move |x: Pixels, b: Bounds<Pixels>| {
            let room = f32::from(b.size.width).max(1.);
            let frac = (f32::from(x - b.origin.x) / room).clamp(0., 1.);
            min + (frac * (max - min) as f32).round() as u16
        };
        let track = div()
            .id(("slider", item as usize))
            .relative()
            .w(px(144.))
            .h(px(26.))
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| capture.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(px(11.))
                    .left_0()
                    .right_0()
                    .h(px(4.))
                    .rounded_full()
                    .bg(p.pressed)
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(p.accent),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(5.))
                    .left(relative(fraction))
                    .ml(px(-8.))
                    .size(px(16.))
                    .rounded_full()
                    .bg(p.card)
                    .border(BORDER)
                    .border_color(p.border)
                    .child(
                        div()
                            .mt(px(3.))
                            .ml(px(3.))
                            .size(px(8.))
                            .rounded_full()
                            .bg(p.accent),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                    view.set_slider(item, progress(event.position.x, down.get()), cx);
                }),
            )
            .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    view.set_slider(item, progress(event.position.x, bounds.get()), cx);
                }
            }));
        h_flex()
            .gap_3()
            .child(track)
            .child(div().w(px(40.)).text_right().text_color(p.muted).child(
                if matches!(item, Slider::SnapDistance | Slider::SnapGap) {
                    format!("{value} px")
                } else {
                    format!("{value}%")
                },
            ))
            .into_any_element()
    }

    fn glass_cards(&self, look: &Look, p: surface::Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        [
            (Slider::Frost, I::Sparkles, "Frost"),
            (Slider::Tint, I::Palette, "Tint"),
            (Slider::Refraction, I::Layers, "Refraction"),
            (Slider::Saturation, I::Paintbrush, "Saturation"),
            (Slider::Surface, I::Monitor, "Surface strength"),
        ]
        .into_iter()
        .map(|(item, glyph, title)| {
            card(
                p,
                glyph,
                look.locale().text(title),
                self.slider(item, look, p, cx),
            )
            .into_any_element()
        })
        .collect()
    }
}

pub(super) fn button(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    p: surface::Palette,
    primary: bool,
) -> Stateful<Div> {
    let (fill, ink, hover, pressed) = if primary {
        (
            p.accent,
            p.accent_text,
            p.accent.opacity(0.82),
            p.accent.opacity(0.70),
        )
    } else {
        (p.hover, p.text, p.pressed, p.pressed)
    };
    typography::BODY
        .apply(h_flex())
        .id(id)
        .role(Role::Button)
        .h(tokens::input::FIELD_HEIGHT)
        .px(space::LG)
        .gap_2()
        .items_center()
        .justify_center()
        .rounded(radius::SMALL)
        .border(BORDER)
        .border_color(if primary { fill } else { p.border })
        .bg(fill)
        .text_color(ink)
        .hover(|style| style.bg(hover))
        .active(|style| style.bg(pressed))
        .cursor_pointer()
        .child(title.into())
}

// Structure follows RustyFiles' MIT-licensed settings_view.rs card shell and card body.
fn card(p: surface::Palette, glyph: I, title: &'static str, control: AnyElement) -> Div {
    v_flex()
        .w_full()
        .rounded(radius::MEDIUM)
        .bg(p.hover)
        .border(BORDER)
        .border_color(p.border)
        .child(
            h_flex()
                .min_h(px(57.))
                .px(space::LG)
                .py(space::SM)
                .gap(space::LG)
                .items_center()
                .child(Icon::new(glyph).size(icon::LG).text_color(p.text))
                .child(
                    typography::BODY
                        .apply(div())
                        .min_w_0()
                        .flex_1()
                        .child(title),
                )
                .child(control),
        )
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.host.resolved(&self.draft);
        let locale = look.locale();
        let tr = |text: &'static str| locale.text(text);
        window.set_rem_size(px(16. * f32::from(look.text_percent) / 100.));
        let p = surface::Palette::from(&look);
        let glass_ready = self.glass.as_ref().is_some_and(surface::Glass::ready);
        let background = if glass_ready || self.fallback != WindowBackgroundAppearance::Opaque {
            p.window
        } else {
            Hsla { a: 1., ..p.window }
        };
        let bar = title_bar::TitleBar {
            surface: title_bar::Surface::Window {
                background: transparent_black(),
                text: p.text,
                hover: p.hover,
                pressed: p.pressed,
            },
            labels: title_bar::Labels {
                close: tr("Close"),
                minimize: tr("Minimize"),
                maximize: tr("Maximize"),
                restore: tr("Restore"),
            },
            height: tokens::caption::HEIGHT,
            content: h_flex()
                .items_center()
                .gap_2()
                .child(Icon::new(I::Settings).size(icon::SM))
                .child(
                    typography::BODY
                        .apply(div())
                        .child(tr("RustyFences Settings")),
                )
                .into_any_element(),
        };
        let nav = v_flex()
            .id("settings-navigation")
            .w(px(168.))
            .h_full()
            .flex_shrink_0()
            .overflow_y_scroll()
            .px_3()
            .pt_4()
            .pb_2()
            .gap_2()
            .children(
                [
                    (Page::Appearance, I::Palette),
                    (Page::Glass, I::Sparkles),
                    (Page::Snapping, I::LayoutGrid),
                    (Page::Interaction, I::Settings),
                    (Page::Desktop, I::Monitor),
                    (Page::Fences, I::Layers),
                    (Page::Layouts, I::Archive),
                    (Page::About, I::Info),
                ]
                .into_iter()
                .filter(|(page, _)| *page != Page::Fences || !self.fences.is_empty())
                .map(|(page, glyph)| {
                    let label = tr(page.title());
                    h_flex()
                        .id(("page", page as usize))
                        .role(Role::Button)
                        .aria_label(label)
                        .tooltip(move |_, cx| rf_ui::tooltip::text(label, cx))
                        .w_full()
                        .flex_shrink_0()
                        .rounded(radius::SMALL)
                        .px_3()
                        .py_2()
                        .gap_2()
                        .cursor_pointer()
                        .bg(if self.page == page {
                            p.pressed
                        } else {
                            transparent_black()
                        })
                        .hover(|style| style.bg(p.hover))
                        .child(div().flex_shrink_0().child(Icon::new(glyph).size(icon::MD)))
                        .child(
                            typography::BODY
                                .apply(div())
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .child(label),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.page = page;
                            view.expanded = None;
                            view.scroll.set_offset(Point::default());
                            cx.notify();
                        }))
                }),
            );
        let status = if self.page == Page::Fences {
            "Appearance and organization of the selected fence or tab"
        } else if self.page == Page::Interaction {
            "File selection, scrolling, and hover behavior"
        } else if self.page == Page::Desktop {
            "Desktop gestures and visibility of grouped files"
        } else if self.page == Page::Layouts {
            "Sorting rules, snapshots, display profiles, and configuration files"
        } else if self.page == Page::About {
            "RustyFences"
        } else if self.page == Page::Snapping {
            "Hold Alt while dragging to bypass snapping"
        } else if self.page == Page::Glass {
            if self.draft.glass.is_none() {
                "Following RustyFiles glass values where available"
            } else {
                "Custom glass values"
            }
        } else if self.available {
            "RustyFiles appearance is available for this profile"
        } else {
            "This profile has not published a RustyFiles appearance"
        };
        let reset = if self.page == Page::Fences {
            button("reset-fence", tr("Reset fence appearance"), p, false).on_click(cx.listener(
                |view, _, _, cx| {
                    view.edit_fences(|fence| {
                        fence.style = Style {
                            portal_copy_drop: fence.style.portal_copy_drop,
                            portal_move_drop: fence.style.portal_move_drop,
                            portal_recycle: fence.style.portal_recycle,
                            ..Style::default()
                        };
                        fence.title_icon = None;
                        fence.font = None;
                    });
                    view.expanded = None;
                    cx.notify();
                },
            ))
        } else if self.page == Page::Interaction {
            button("reset-interaction", tr("Reset interaction"), p, false).on_click(cx.listener(
                |view, _, _, cx| {
                    let old = view.draft.interaction;
                    view.draft.interaction = Interaction {
                        show_hidden_files: old.show_hidden_files,
                        hide_grouped_desktop_icons: old.hide_grouped_desktop_icons,
                        hide_grouped_desktop_files: old.hide_grouped_desktop_files,
                        ..Default::default()
                    };
                    view.expanded = None;
                    cx.notify();
                },
            ))
        } else if self.page == Page::Desktop {
            button("reset-desktop", tr("Reset desktop options"), p, false).on_click(cx.listener(
                |view, _, _, cx| {
                    let defaults = Interaction::default();
                    view.draft.desktop_double_click = Appearance::default().desktop_double_click;
                    view.draft.interaction.show_hidden_files = defaults.show_hidden_files;
                    view.draft.interaction.hide_grouped_desktop_icons =
                        defaults.hide_grouped_desktop_icons;
                    view.draft.interaction.hide_grouped_desktop_files =
                        defaults.hide_grouped_desktop_files;
                    view.expanded = None;
                    cx.notify();
                },
            ))
        } else if self.page == Page::Snapping {
            button("reset-snapping", tr("Reset snapping"), p, false).on_click(cx.listener(
                |view, _, _, cx| {
                    view.draft.snapping = Default::default();
                    view.expanded = None;
                    cx.notify();
                },
            ))
        } else if self.page == Page::Glass {
            button("follow", tr("Follow RustyFiles values"), p, false).on_click(cx.listener(
                |view, _, _, cx| {
                    view.draft.glass = None;
                    cx.notify();
                },
            ))
        } else {
            button("follow", tr("Use RustyFiles appearance"), p, false)
                .on_click(cx.listener(|view, _, w, cx| view.follow(w, cx)))
        };
        let cards = if self.page == Page::Fences {
            let mut cards: Vec<_> = [
                (Choice::Fence, I::Layers, "Fence"),
                (Choice::FenceTargets, I::Layers, "Edit multiple fences"),
                (Choice::FenceView, I::LayoutGrid, "View"),
                (Choice::FenceNames, I::FileText, "File names"),
                (Choice::FenceIcons, I::LayoutGrid, "Icon size"),
                (Choice::FenceSort, I::Rows3, "Sort by"),
                (Choice::FenceReverse, I::Rows3, "Reverse order"),
                (Choice::FenceGroupDate, I::Rows3, "Group by date"),
                (Choice::FenceFoldersFirst, I::Layers, "Folders first"),
                (
                    Choice::FenceAutoHeight,
                    I::LayoutGrid,
                    "Fit height automatically",
                ),
                (Choice::FenceHideEmpty, I::Monitor, "Hide when empty"),
                (Choice::FenceTextSize, I::Type, "Fence text size"),
                (Choice::FenceTitleAlign, I::Rows3, "Title alignment"),
                (Choice::FenceLabelAlign, I::Rows3, "File name alignment"),
                (Choice::FenceLabelLines, I::FileText, "Grid label lines"),
                (Choice::FenceIconSpacing, I::LayoutGrid, "Grid icon spacing"),
                (Choice::FenceColumns, I::LayoutGrid, "Maximum grid columns"),
                (Choice::DetailsWidth, I::Rows3, "Details area width"),
                (
                    Choice::DetailsColumn(DetailsColumn::Date),
                    I::Rows3,
                    "Date modified column",
                ),
                (
                    Choice::DetailsColumn(DetailsColumn::Kind),
                    I::Rows3,
                    "Type column",
                ),
                (
                    Choice::DetailsColumn(DetailsColumn::Size),
                    I::Rows3,
                    "Size column",
                ),
            ]
            .into_iter()
            .map(|(setting, glyph, label)| self.setting_choice(setting, glyph, label, p, cx))
            .collect();
            let font = button(
                "fence-font",
                self.fences[self.selected]
                    .font
                    .clone()
                    .unwrap_or_else(|| tr("Choose font…").into()),
                p,
                false,
            )
            .on_click(cx.listener(|view, _, w, cx| {
                let look = view.host.resolved(&view.draft);
                let initial = view.fences[view.selected]
                    .font
                    .as_deref()
                    .unwrap_or(&look.font);
                if let Some(font) = system::pick_font(HWND(surface::hwnd(w) as *mut _), initial) {
                    view.edit_fences(|fence| fence.font = Some(font.clone()));
                    cx.notify();
                }
            }));
            let clear_font = button("fence-font-reset", tr("Follow add-on"), p, false).on_click(
                cx.listener(|view, _, _, cx| {
                    view.edit_fences(|fence| fence.font = None);
                    cx.notify();
                }),
            );
            cards.push(
                card(
                    p,
                    I::Type,
                    tr("Fence font"),
                    h_flex()
                        .gap_2()
                        .child(font)
                        .child(clear_font)
                        .into_any_element(),
                )
                .into_any_element(),
            );
            let color = button("fence-color", tr("Choose color…"), p, false).on_click(cx.listener(
                |view, _, w, cx| {
                    let fence = &view.fences[view.selected];
                    let current = fence
                        .style
                        .color
                        .unwrap_or_else(|| view.host.resolved(&view.draft).accent());
                    if let Some(color) =
                        system::pick_color(HWND(surface::hwnd(w) as *mut _), current)
                    {
                        view.edit_fences(|fence| fence.style.color = Some(color));
                        cx.notify();
                    }
                },
            ));
            let clear_color = button("fence-color-reset", tr("Use accent"), p, false).on_click(
                cx.listener(|view, _, _, cx| {
                    view.edit_fences(|fence| fence.style.color = None);
                    cx.notify();
                }),
            );
            cards.push(
                card(
                    p,
                    I::Paintbrush,
                    tr("Fence color"),
                    v_flex()
                        .items_end()
                        .gap_2()
                        .child(self.swatches(true, p, cx))
                        .child(h_flex().gap_2().child(color).child(clear_color))
                        .into_any_element(),
                )
                .into_any_element(),
            );
            let icon = button("fence-icon", tr("Choose icon…"), p, false).on_click(cx.listener(
                |view, _, w, cx| {
                    if let Some(path) = system::pick_icon(HWND(surface::hwnd(w) as *mut _)) {
                        view.edit_fences(|fence| fence.title_icon = Some(path.clone()));
                        cx.notify();
                    }
                },
            ));
            let clear_icon = button("fence-icon-reset", tr("No icon"), p, false).on_click(
                cx.listener(|view, _, _, cx| {
                    view.edit_fences(|fence| {
                        fence.style.auto_title_icon = false;
                        fence.title_icon = None;
                    });
                    cx.notify();
                }),
            );
            cards.push(
                card(
                    p,
                    I::FileText,
                    tr("Title icon"),
                    h_flex()
                        .gap_2()
                        .child(icon)
                        .child(clear_icon)
                        .into_any_element(),
                )
                .into_any_element(),
            );
            if self.fences[self.selected].portal {
                cards.extend(
                    [
                        (
                            Choice::PortalCopy,
                            I::Folder,
                            "Copy dropped files into this folder",
                        ),
                        (
                            Choice::PortalMove,
                            I::Folder,
                            "Allow Shift-drag to move files",
                        ),
                        (
                            Choice::PortalRecycle,
                            I::Trash,
                            "Enable Move to Recycle Bin",
                        ),
                    ]
                    .into_iter()
                    .map(|(setting, glyph, label)| {
                        self.setting_choice(setting, glyph, label, p, cx)
                    }),
                );
            }
            cards
        } else if self.page == Page::Interaction {
            [
                (Choice::SingleClickFiles, I::FileText, "Open files"),
                (
                    Choice::MarqueeSelection,
                    I::LayoutGrid,
                    "Drag a rectangle to select files",
                ),
                (Choice::AlwaysShowScrollbars, I::Rows3, "Show scrollbars"),
                (
                    Choice::HoverPeek,
                    I::Layers,
                    "Preview rolled-up fences on hover",
                ),
                (Choice::TypeToFilter, I::FileText, "Type to filter files"),
                (Choice::TabHover, I::Layers, "Switch tabs on hover"),
                (Choice::RollSpeed, I::Sparkles, "Roll animation speed"),
                (Choice::HoverOpenDelay, I::Settings, "Hover preview delay"),
                (Choice::HoverCloseDelay, I::Settings, "Hover close delay"),
                (
                    Choice::DoubleClickRoll,
                    I::Layers,
                    "Double-click titles to roll up",
                ),
                (
                    Choice::PushExpanded,
                    I::LayoutGrid,
                    "Push fences below a preview",
                ),
                (Choice::FileTooltips, I::FileText, "Show file tooltips"),
            ]
            .into_iter()
            .map(|(setting, glyph, label)| self.setting_choice(setting, glyph, label, p, cx))
            .collect()
        } else if self.page == Page::Desktop {
            [
                (
                    Choice::QuickHide,
                    I::Monitor,
                    "Hide fences with a desktop double-click",
                ),
                (Choice::ShowHiddenFiles, I::FileText, "Show hidden files"),
                (
                    Choice::HostDesktopIcons,
                    I::Monitor,
                    "Hide grouped RustyFiles desktop icons",
                ),
                (
                    Choice::DesktopFileAttributes,
                    I::Monitor,
                    "Hide grouped desktop files using Windows attributes",
                ),
            ]
            .into_iter()
            .map(|(setting, glyph, label)| self.setting_choice(setting, glyph, label, p, cx))
            .collect()
        } else if self.page == Page::About {
            let link = |id, label, url| {
                button(id, label, p, false)
                    .role(Role::Link)
                    .child(Icon::new(I::ExternalLink).size(icon::SM))
                    .on_click(move |_, _, cx| cx.open_url(url))
                    .into_any_element()
            };
            [
                card(
                    p,
                    I::Info,
                    tr("Version"),
                    typography::BODY
                        .apply(div())
                        .child(env!("CARGO_PKG_VERSION"))
                        .into_any_element(),
                ),
                card(
                    p,
                    I::User,
                    tr("Creator"),
                    link(
                        "creator",
                        env!("CARGO_PKG_AUTHORS"),
                        "https://makoto.com.pl",
                    ),
                ),
                card(
                    p,
                    I::Code,
                    tr("Source code"),
                    link("source", "GitHub", env!("CARGO_PKG_REPOSITORY")),
                ),
                card(
                    p,
                    I::FileText,
                    tr("License"),
                    link(
                        "license",
                        "GNU AGPL v3",
                        concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE"),
                    ),
                ),
            ]
            .into_iter()
            .map(IntoElement::into_any_element)
            .chain(std::iter::once(
                h_flex()
                    .pt_2()
                    .child(
                        button("open-welcome", tr("Run introduction"), p, false)
                            .tab_index(0)
                            .on_click(cx.listener(|view, _, _, cx| {
                                let host = view.host.clone();
                                let appearance = view.original_appearance.clone();
                                let launch = super::welcome::Launch::Replay(view.reply.clone());
                                cx.defer(move |app| {
                                    super::welcome::show(app, host, appearance, launch)
                                });
                            })),
                    )
                    .into_any_element(),
            ))
            .collect()
        } else if self.page == Page::Layouts {
            self.page
                .entries()
                .iter()
                .zip(LAYOUT_TOOLS)
                .enumerate()
                .map(|(index, ((label, _), tool))| {
                    card(
                        p,
                        if matches!(tool, SettingsTool::Rules) {
                            I::ArrowDownUp
                        } else {
                            I::Archive
                        },
                        tr(label),
                        button(("layout-tool", index), tr("Open"), p, false)
                            .on_click(cx.listener(move |view, _, _, _| {
                                let _ = view.reply.send(SettingsEvent::Tool(tool));
                            }))
                            .into_any_element(),
                    )
                    .into_any_element()
                })
                .collect()
        } else if self.page == Page::Snapping {
            [
                (Choice::SnapEdges, I::Monitor, "Monitor edges"),
                (Choice::SnapFences, I::Layers, "Neighboring fences"),
                (Choice::SnapCenter, I::LayoutGrid, "Monitor center lines"),
                (
                    Choice::SnapCells,
                    I::LayoutGrid,
                    "Resize to whole rows and columns",
                ),
                (
                    Choice::SnapAllowOverlap,
                    I::Layers,
                    "Allow fences to overlap",
                ),
            ]
            .into_iter()
            .map(|(setting, glyph, label)| self.setting_choice(setting, glyph, label, p, cx))
            .chain([
                card(
                    p,
                    I::Monitor,
                    tr("Snap distance"),
                    self.slider(Slider::SnapDistance, &look, p, cx),
                )
                .into_any_element(),
                self.setting_choice(
                    Choice::SnapGuides,
                    I::LayoutGrid,
                    "Show alignment guides",
                    p,
                    cx,
                ),
                card(
                    p,
                    I::Layers,
                    tr("Gap between fences"),
                    self.slider(Slider::SnapGap, &look, p, cx),
                )
                .into_any_element(),
            ])
            .collect()
        } else if self.page == Page::Glass {
            self.glass_cards(&look, p, cx)
        } else {
            let accent = button("accent", tr("Choose color…"), p, false).on_click(cx.listener(
                |view, _, w, cx| {
                    let look = view.host.resolved(&view.draft);
                    if let Some(value) =
                        system::pick_color(HWND(surface::hwnd(w) as *mut _), look.accent())
                    {
                        view.draft.accent = Some(value);
                        view.update_look(w, cx);
                    }
                },
            ));
            let reset_accent = button("accent-reset", tr("Use RustyFiles accent"), p, false)
                .on_click(cx.listener(|view, _, window, cx| {
                    view.draft.accent = None;
                    view.update_look(window, cx);
                }));
            let font_picker = button(
                "font",
                self.draft
                    .font
                    .clone()
                    .unwrap_or_else(|| tr("Choose font…").into()),
                p,
                false,
            )
            .on_click(cx.listener(|view, _, w, cx| {
                let look = view.host.resolved(&view.draft);
                if let Some(value) = system::pick_font(HWND(surface::hwnd(w) as *mut _), &look.font)
                {
                    view.draft.font = Some(value);
                    view.update_look(w, cx);
                }
            }));
            vec![
                self.setting_choice(Choice::Language, I::Languages, "Language", p, cx),
                self.setting_choice(Choice::Theme, I::Palette, "Theme", p, cx),
                self.setting_choice(Choice::Material, I::Layers, "Window material", p, cx),
                card(
                    p,
                    I::Paintbrush,
                    tr("Accent color"),
                    v_flex()
                        .items_end()
                        .gap_2()
                        .child(self.swatches(false, p, cx))
                        .child(h_flex().gap_2().child(accent).child(reset_accent))
                        .into_any_element(),
                )
                .into_any_element(),
                card(
                    p,
                    I::Type,
                    tr("Interface font"),
                    font_picker.into_any_element(),
                )
                .into_any_element(),
                card(
                    p,
                    I::Type,
                    tr("Text size"),
                    self.slider(Slider::Text, &look, p, cx),
                )
                .into_any_element(),
                card(
                    p,
                    I::Layers,
                    tr("Title bar opacity"),
                    self.slider(Slider::Opacity, &look, p, cx),
                )
                .into_any_element(),
                self.setting_choice(Choice::Names, I::FileText, "File names", p, cx),
                self.setting_choice(Choice::Menus, I::Rows3, "Context menu density", p, cx),
                self.setting_choice(Choice::Items, I::LayoutGrid, "Item density", p, cx),
                self.setting_choice(Choice::Motion, I::Sparkles, "Animations", p, cx),
            ]
        };
        let searching = !self.search.read(cx).value().trim().is_empty();
        let panel =
            v_flex()
                .id("settings-page")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .p_4()
                .gap_2()
                .child(typography::TITLE.apply(div()).child(if searching {
                    tr("Search results")
                } else {
                    tr(self.page.title())
                }))
                .when(searching, |panel| {
                    let results: Vec<_> = self.matches(cx).collect();
                    panel
                        .children(
                            (results.is_empty()).then(|| {
                                div().text_color(p.muted).child(tr("No matching settings"))
                            }),
                        )
                        .children(results.into_iter().enumerate().map(
                            |(i, (page, index, name))| {
                                button(
                                    ("setting-result", i),
                                    format!("{name} · {}", tr(page.title())),
                                    p,
                                    false,
                                )
                                .justify_start()
                                .on_click(cx.listener(
                                    move |view, _, window, cx| {
                                        view.open_setting(page, index, window, cx)
                                    },
                                ))
                            },
                        ))
                })
                .when(!searching, |panel| {
                    panel
                        .child(
                            typography::BODY
                                .apply(div())
                                .text_color(p.muted)
                                .child(tr(status)),
                        )
                        .when(self.page.has_reset(), |panel| {
                            panel.child(h_flex().py_2().child(reset))
                        })
                        .children(cards)
                });
        let actions = h_flex()
            .justify_end()
            .px_4()
            .py_3()
            .gap_2()
            .border_t(BORDER)
            .border_color(p.divider)
            .child(button("close", tr("Close"), p, false).on_click(|_, w, _| w.remove_window()))
            .child(
                button("apply", tr("Apply"), p, true)
                    .on_click(cx.listener(|view, _, _, cx| view.apply(cx))),
            );
        v_flex()
            .id("rustyfences-settings")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(background)
            .font(font(look.font))
            .text_color(p.text)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "f" if event.keystroke.modifiers.control => {
                        view.search.update(cx, |input, cx| {
                            input.focus(window, cx);
                            input.select_all(window, cx);
                        });
                        cx.stop_propagation();
                    }
                    "escape" if !view.search.read(cx).value().is_empty() => {
                        view.search
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        cx.stop_propagation();
                    }
                    "escape" => window.remove_window(),
                    "enter" if event.keystroke.modifiers.control => view.apply(cx),
                    _ => {}
                }
            }))
            .child(bar)
            .child(
                div()
                    .px_4()
                    .pt_3()
                    .child(Input::new(&self.search, |_, _, _, _| {}).clear_button(tr("Clear"))),
            )
            .child(
                h_flex()
                    .items_start()
                    .flex_1()
                    .min_h_0()
                    .child(nav)
                    .child(panel.h_full()),
            )
            .child(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Appearance, FenceOptions, GridLabelLines, ItemView, PathBuf, SettingsResult, Style, system,
    };

    #[test]
    fn applying_a_settings_draft_preserves_live_fence_edits() {
        let base = FenceOptions {
            id: "folder".into(),
            title: "Work".into(),
            style: Style::default(),
            title_icon: None,
            font: None,
            portal: true,
        };
        let mut draft = base.clone();
        draft.style.color = Some(system::COLOR_PRESETS[2].0);
        draft.style.grid_label_lines = GridLabelLines::Three;
        draft.style.portal_copy_drop = true;
        let mut live = Style {
            item_view: ItemView::Details,
            reverse: true,
            ..Style::default()
        };
        let mut icon = Some(PathBuf::from("new-icon.png"));
        let mut font = None;
        draft.merge(&base, &mut live, &mut icon, &mut font, true);
        assert_eq!(live.color, draft.style.color);
        assert_eq!(live.grid_label_lines, GridLabelLines::Three);
        assert!(live.portal_copy_drop);
        assert_eq!(live.item_view, ItemView::Details);
        assert!(live.reverse);
        assert_eq!(icon, Some(PathBuf::from("new-icon.png")));

        let base = Appearance::default();
        let mut draft = base.clone();
        draft.accent = Some(system::COLOR_PRESETS[0].0);
        draft.language = Some("de-DE".into());
        let mut current = base.clone();
        current.snapping.gap = 8;
        let applied = SettingsResult {
            previous_appearance: base,
            appearance: draft,
            fences: vec![],
        }
        .merge_appearance(current);
        assert_eq!(applied.accent, Some(system::COLOR_PRESETS[0].0));
        assert_eq!(applied.language.as_deref(), Some("de-DE"));
        assert_eq!(applied.snapping.gap, 8);
    }
}

use crate::{
    organize::{DesktopGroup, Rule, SmartSearch},
    placement::Edge,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const LAYOUT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub version: u32,
    pub zones: Vec<Zone>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stacks: Vec<Stack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_exclusions: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub id: String,
    pub title: String,
    pub bounds: Bounds,
    pub content: ZoneContent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_group: Option<DesktopGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_icon: Option<PathBuf>,
    #[serde(default)]
    pub style: Style,
    #[serde(default)]
    pub dock: Option<Edge>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rolled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dock_open: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<[u8; 16]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ZoneContent {
    Group {
        items: Vec<PathBuf>,
    },
    Folder {
        path: PathBuf,
    },
    Smart {
        search: SmartSearch,
    },
    Note {
        text: String,
    },
    Clock,
    Script {
        path: PathBuf,
        interval_minutes: u16,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Stack {
    /// Old layouts use their first tab as the window owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    pub tabs: Vec<String>,
    pub active: String,
}

impl Stack {
    pub fn owner(&self) -> &str {
        self.owner.as_deref().unwrap_or(&self.tabs[0])
    }

    fn keep_owner(&mut self, owner: String) {
        self.owner = (self.tabs[0] != owner).then_some(owner);
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    pub icon: Icon,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_title_icon: bool,
    pub color: Option<[u8; 3]>,
    #[serde(skip_serializing_if = "ItemView::is_grid")]
    pub item_view: ItemView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_names: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_size: Option<u16>,
    #[serde(skip_serializing_if = "SortOrder::is_manual")]
    pub sort: SortOrder,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub group_by_date: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub folders_first: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_height: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_empty: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_percent: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_align: Option<Alignment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_align: Option<Alignment>,
    #[serde(skip_serializing_if = "GridLabelLines::is_default")]
    pub grid_label_lines: GridLabelLines,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_gap: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_columns: Option<u8>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub portal_copy_drop: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub portal_move_drop: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub portal_recycle: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details_width: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details_columns: Option<[u16; 3]>,
    #[serde(rename = "material", skip_serializing)]
    pub legacy_material: Material,
}

impl Style {
    pub fn detail_columns(self) -> [u16; 3] {
        self.details_columns.unwrap_or([96, 64, 64])
    }

    pub fn set_group_by_date(&mut self, enabled: bool) {
        self.group_by_date = enabled;
        if enabled {
            self.sort = SortOrder::Date;
        }
    }

    pub fn set_sort(&mut self, sort: SortOrder) {
        self.sort = sort;
        if sort != SortOrder::Date {
            self.group_by_date = false;
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemView {
    #[default]
    Grid,
    List,
    Details,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GridLabelLines {
    #[default]
    Two,
    Three,
}

impl GridLabelLines {
    fn is_default(&self) -> bool {
        *self == Self::Two
    }

    pub fn count(self) -> u32 {
        match self {
            Self::Two => 2,
            Self::Three => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    Manual,
    Name,
    Type,
    Size,
    Date,
}

impl SortOrder {
    fn is_manual(&self) -> bool {
        *self == Self::Manual
    }
    pub fn uses_metadata(self) -> bool {
        matches!(self, Self::Size | Self::Date)
    }
}

impl ItemView {
    fn is_grid(&self) -> bool {
        *self == Self::Grid
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub material: Material,
    pub title_opacity: u8,
    #[serde(skip_serializing_if = "Theme::is_host")]
    pub theme: Theme,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<[u8; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_percent: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glass: Option<GlassAppearance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_menus: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_items: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animations: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_file_names: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub desktop_double_click: bool,
    #[serde(skip_serializing_if = "Snapping::is_default")]
    pub snapping: Snapping,
    #[serde(skip_serializing_if = "Interaction::is_default")]
    pub interaction: Interaction,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Interaction {
    pub single_click_files: bool,
    pub marquee_selection: bool,
    pub always_show_scrollbars: bool,
    pub hover_peek: bool,
    pub type_to_filter: bool,
    pub switch_tabs_on_hover: bool,
    pub roll_duration: u16,
    pub hover_open_delay: u16,
    pub hover_close_delay: u16,
    pub double_click_roll: bool,
    pub push_expanded: bool,
    pub file_tooltips: bool,
    pub show_hidden_files: bool,
    pub hide_grouped_desktop_icons: bool,
    pub hide_grouped_desktop_files: bool,
}

impl Interaction {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for Interaction {
    fn default() -> Self {
        Self {
            single_click_files: false,
            marquee_selection: true,
            always_show_scrollbars: false,
            hover_peek: true,
            type_to_filter: true,
            switch_tabs_on_hover: false,
            roll_duration: 280,
            hover_open_delay: 140,
            hover_close_delay: 210,
            double_click_roll: true,
            push_expanded: false,
            file_tooltips: true,
            show_hidden_files: false,
            hide_grouped_desktop_icons: true,
            hide_grouped_desktop_files: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Snapping {
    pub monitor_edges: bool,
    pub other_fences: bool,
    pub center_lines: bool,
    pub resize_cells: bool,
    pub allow_overlap: bool,
    pub guide_lines: bool,
    pub distance: u32,
    pub gap: u32,
}

impl Snapping {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for Snapping {
    fn default() -> Self {
        Self {
            monitor_edges: true,
            other_fences: true,
            center_lines: true,
            resize_cells: false,
            allow_overlap: true,
            guide_lines: false,
            distance: 18,
            gap: 8,
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            material: Material::default(),
            title_opacity: 55,
            theme: Theme::Host,
            language: None,
            accent: None,
            font: None,
            text_percent: None,
            glass: None,
            compact_menus: None,
            compact_items: None,
            animations: None,
            hide_file_names: false,
            desktop_double_click: true,
            snapping: Snapping::default(),
            interaction: Interaction::default(),
        }
    }
}

fn is_true(value: &bool) -> bool {
    *value
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Host,
    Light,
    Dark,
    Black,
}

impl Theme {
    fn is_host(&self) -> bool {
        *self == Self::Host
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct GlassAppearance {
    pub frost: u8,
    pub tint: u8,
    pub refraction: u8,
    pub saturation: u8,
    pub surface: u8,
}

impl Default for GlassAppearance {
    fn default() -> Self {
        Self {
            frost: 52,
            tint: 50,
            refraction: 67,
            saturation: 62,
            surface: 50,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    #[default]
    Grid,
    Folder,
    Star,
    Work,
    Archive,
    Music,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    #[default]
    Host,
    Solid,
    Glass,
    MicaAlt,
    Blur,
    LiquidGlass,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            version: LAYOUT_VERSION,
            zones: Vec::new(),
            stacks: Vec::new(),
            appearance: None,
            rules: Vec::new(),
            rule_exclusions: Vec::new(),
        }
    }
}

impl Layout {
    pub fn remap_path(&mut self, from: &Path, to: &Path) {
        let remap = |path: &mut PathBuf| {
            if let Ok(suffix) = path.strip_prefix(from) {
                *path = if suffix.as_os_str().is_empty() {
                    to.to_owned()
                } else {
                    to.join(suffix)
                };
            }
        };
        for zone in &mut self.zones {
            match &mut zone.content {
                ZoneContent::Group { items } => {
                    items.iter_mut().for_each(remap);
                    let mut known = HashSet::new();
                    items.retain(|path| known.insert(path.clone()));
                }
                ZoneContent::Folder { path } => remap(path),
                ZoneContent::Smart { search } => remap(&mut search.root),
                ZoneContent::Script { path, .. } => remap(path),
                ZoneContent::Note { .. } | ZoneContent::Clock => {}
            }
            if let Some(icon) = &mut zone.title_icon {
                remap(icon);
            }
        }
        self.rules
            .iter_mut()
            .for_each(|rule| remap(&mut rule.source));
        self.rule_exclusions.iter_mut().for_each(remap);
        let mut known = HashSet::new();
        self.rule_exclusions
            .retain(|path| known.insert(path.clone()));
    }

    pub fn appearance(&self) -> Appearance {
        self.appearance.clone().map_or_else(
            || Appearance {
                material: self
                    .zones
                    .iter()
                    .map(|zone| zone.style.legacy_material)
                    .find(|&material| material != Material::Host)
                    .unwrap_or_default(),
                ..Appearance::default()
            },
            |mut appearance| {
                appearance.title_opacity = appearance.title_opacity.min(100);
                appearance.text_percent = appearance
                    .text_percent
                    .map(|percent| percent.clamp(80, 175));
                appearance
            },
        )
    }

    pub fn zone(&self, id: &str) -> Option<&Zone> {
        self.zones.iter().find(|zone| zone.id == id)
    }

    pub fn zone_mut(&mut self, id: &str) -> Option<&mut Zone> {
        self.zones.iter_mut().find(|zone| zone.id == id)
    }

    pub fn stack(&self, id: &str) -> Option<&Stack> {
        self.stacks
            .iter()
            .find(|stack| stack.tabs.iter().any(|tab| tab == id))
    }

    pub fn select(&mut self, id: &str) {
        if let Some(stack) = self
            .stacks
            .iter_mut()
            .find(|stack| stack.tabs.iter().any(|tab| tab == id))
        {
            stack.active = id.to_owned();
        }
    }

    pub fn merge(&mut self, source: &str, target: &str) {
        self.merge_at(source, target, usize::MAX);
    }

    pub fn merge_at(&mut self, source: &str, target: &str, slot: usize) {
        if source == target
            || self.zone(source).is_none()
            || self.zone(target).is_none()
            || self
                .stack(source)
                .is_some_and(|stack| stack.tabs.iter().any(|tab| tab == target))
        {
            return;
        }
        let source = self.take_stack(source);
        let mut target = self.take_stack(target);
        let owner = target.owner().to_owned();
        target.active = source.active;
        let slot = slot.min(target.tabs.len());
        target.tabs.splice(slot..slot, source.tabs);
        target.keep_owner(owner);
        self.stacks.push(target);
    }

    pub fn reorder_tab(&mut self, id: &str, slot: usize) {
        let Some(stack) = self
            .stacks
            .iter_mut()
            .find(|stack| stack.tabs.iter().any(|tab| tab == id))
        else {
            return;
        };
        let index = stack
            .tabs
            .iter()
            .position(|tab| tab == id)
            .expect("tab in stack");
        let owner = stack.owner().to_owned();
        let tab = stack.tabs.remove(index);
        let slot = slot
            .saturating_sub(usize::from(index < slot))
            .min(stack.tabs.len());
        stack.tabs.insert(slot, tab);
        stack.keep_owner(owner);
    }

    pub fn detach(&mut self, id: &str) {
        let Some(index) = self
            .stacks
            .iter()
            .position(|stack| stack.tabs.iter().any(|tab| tab == id))
        else {
            return;
        };
        let mut stack = self.stacks.remove(index);
        let owner = self.zone(stack.owner()).expect("validated stack");
        let (bounds, dock, rolled, dock_open, locked, desktop, keep_visible) = (
            owner.bounds,
            owner.dock,
            owner.rolled,
            owner.dock_open,
            owner.locked,
            owner.desktop,
            owner.keep_visible,
        );
        let was_owner = stack.owner() == id;
        stack.tabs.retain(|tab| tab != id);
        if was_owner && let Some(next) = self.zone_mut(&stack.tabs[0]) {
            next.bounds = bounds;
            next.dock = dock;
            next.rolled = rolled;
            next.dock_open = dock_open;
            next.locked = locked;
            next.desktop = desktop;
            next.keep_visible = keep_visible;
            stack.owner = None;
        }
        if let Some(zone) = self.zone_mut(id) {
            zone.bounds.x = bounds.x.saturating_add(32);
            zone.bounds.y = bounds.y.saturating_add(52);
            zone.dock = None;
            zone.dock_open = false;
        }
        if stack.active == id {
            stack.active.clone_from(&stack.tabs[0]);
        }
        if stack.tabs.len() > 1 {
            self.stacks.push(stack);
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.detach(id);
        self.zones.retain(|zone| zone.id != id);
        self.rules.retain(|rule| rule.target != id);
    }

    fn take_stack(&mut self, id: &str) -> Stack {
        self.stacks
            .iter()
            .position(|stack| stack.tabs.iter().any(|tab| tab == id))
            .map(|index| self.stacks.remove(index))
            .unwrap_or_else(|| Stack {
                owner: None,
                tabs: vec![id.to_owned()],
                active: id.to_owned(),
            })
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != LAYOUT_VERSION {
            return Err(format!("unsupported layout version {}", self.version));
        }

        let mut ids = HashSet::with_capacity(self.zones.len());
        for zone in &self.zones {
            if zone.id.trim().is_empty() {
                return Err("a zone has an empty id".into());
            }
            if !ids.insert(zone.id.as_str()) {
                return Err(format!("duplicate zone id: {}", zone.id));
            }
            if zone.title.trim().is_empty() {
                return Err(format!("zone {} has an empty title", zone.id));
            }
            if zone.bounds.width == 0 || zone.bounds.height == 0 {
                return Err(format!("zone {} has invalid dimensions", zone.id));
            }

            let paths = match &zone.content {
                ZoneContent::Group { items } => items.as_slice(),
                ZoneContent::Folder { path } => std::slice::from_ref(path),
                ZoneContent::Smart { search }
                    if search.root.is_absolute()
                        && search.filter.valid()
                        && (1..=crate::organize::MAX_RESULTS).contains(&search.limit) =>
                {
                    &[]
                }
                ZoneContent::Smart { .. } => {
                    return Err(format!("zone {} has an invalid smart search", zone.id));
                }
                ZoneContent::Note { text } if text.len() > 32_768 => {
                    return Err(format!("zone {} has a note over 32 KB", zone.id));
                }
                ZoneContent::Script {
                    path,
                    interval_minutes,
                } if !path.is_absolute() || !(1..=1440).contains(interval_minutes) => {
                    return Err(format!("zone {} has invalid script settings", zone.id));
                }
                ZoneContent::Script { .. } => &[],
                ZoneContent::Note { .. } | ZoneContent::Clock => &[],
            };
            if paths.iter().any(|path| path.as_os_str().is_empty()) {
                return Err(format!("zone {} contains an empty path", zone.id));
            }
        }
        for rule in &self.rules {
            if !rule.source.is_absolute()
                || !rule.filter.valid()
                || !self
                    .zone(&rule.target)
                    .is_some_and(|zone| matches!(zone.content, ZoneContent::Group { .. }))
            {
                return Err(
                    "a sorting rule needs an absolute source folder and a group target".into(),
                );
            }
        }

        let mut stacked = HashSet::new();
        for stack in &self.stacks {
            if stack.tabs.len() < 2 || !stack.tabs.contains(&stack.active) {
                return Err("a tab stack must have at least two tabs and an active member".into());
            }
            if stack
                .owner
                .as_ref()
                .is_some_and(|owner| !stack.tabs.contains(owner))
            {
                return Err("a tab stack's window owner must be one of its members".into());
            }
            for tab in &stack.tabs {
                if !ids.contains(tab.as_str()) || !stacked.insert(tab.as_str()) {
                    return Err(format!("invalid or repeated tab: {tab}"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Layout, Material, ZoneContent};

    #[test]
    fn desktop_defaults_preserve_explicit_choices_from_older_profiles() {
        let defaults: Appearance = serde_json::from_str("{}").unwrap();
        assert!(defaults.desktop_double_click);
        assert!(!defaults.interaction.show_hidden_files);
        assert!(defaults.interaction.hide_grouped_desktop_icons);
        assert!(defaults.interaction.hide_grouped_desktop_files);

        let saved: Appearance = serde_json::from_str(
            r#"{"desktop_double_click":false,"interaction":{"show_hidden_files":true,"hide_grouped_desktop_files":false}}"#,
        )
        .unwrap();
        assert!(!saved.desktop_double_click);
        assert!(saved.interaction.show_hidden_files);
        assert!(saved.interaction.hide_grouped_desktop_icons);
        assert!(!saved.interaction.hide_grouped_desktop_files);
    }

    #[test]
    fn existing_material_is_migrated_into_shared_appearance() {
        let mut layout = sample();
        layout.zones[1].style.legacy_material = Material::LiquidGlass;
        assert_eq!(layout.appearance().material, Material::LiquidGlass);
        let appearance = Appearance {
            material: Material::Solid,
            title_opacity: 25,
            ..Appearance::default()
        };
        layout.appearance = Some(appearance.clone());
        let stored = serde_json::to_value(&layout).unwrap();
        assert!(stored["zones"][1]["style"].get("material").is_none());
        let saved: Layout = serde_json::from_value(stored).unwrap();
        assert_eq!(saved.appearance(), appearance);
    }

    fn sample() -> Layout {
        serde_json::from_str(include_str!("../examples/layout.json")).expect("valid example JSON")
    }

    #[test]
    fn dropping_before_the_first_tab_does_not_move_the_window() {
        let mut layout = sample();
        let from = layout.zones[0].id.clone();
        let into = layout.zones[1].id.clone();
        let original = layout.zones[1].bounds;
        layout.merge_at(&from, &into, 0);
        let stack = layout.stack(&into).unwrap();
        assert_eq!(stack.tabs.first(), Some(&from));
        assert_eq!(stack.owner(), into);
        layout.reorder_tab(&into, 0);
        layout.validate().unwrap();
        assert_eq!(layout.zone(&into).unwrap().bounds, original);
        assert_eq!(layout.stack(&into).unwrap().owner(), into);
    }

    #[test]
    fn sample_contains_both_zone_types_and_accepts_negative_coordinates() {
        let layout = sample();

        assert!(layout.zones[1].bounds.x < 0);
        assert!(matches!(layout.zones[0].content, ZoneContent::Group { .. }));
        assert!(matches!(
            layout.zones[1].content,
            ZoneContent::Folder { .. }
        ));
        assert_eq!(layout.validate(), Ok(()));
    }

    #[test]
    fn duplicate_zone_ids_are_rejected() {
        let mut layout = sample();
        layout.zones[1].id = layout.zones[0].id.clone();

        assert_eq!(layout.validate(), Err("duplicate zone id: projects".into()));
    }

    #[test]
    fn unknown_versions_are_rejected() {
        let mut layout = sample();
        layout.version = 2;

        assert_eq!(
            layout.validate(),
            Err("unsupported layout version 2".into())
        );
    }

    #[test]
    fn detaching_the_anchor_keeps_the_rest_of_the_stack_in_place() {
        let mut layout = sample();
        let bounds = layout.zones[1].bounds;
        layout.merge("projects", "downloads");
        assert_eq!(layout.stacks[0].active, "projects");
        layout.select("downloads");
        layout.detach("downloads");
        assert!(layout.stacks.is_empty());
        assert_eq!(layout.zone("projects").unwrap().bounds, bounds);
        assert_ne!(layout.zone("downloads").unwrap().bounds, bounds);
        assert_eq!(layout.validate(), Ok(()));
    }

    #[test]
    fn references_cannot_belong_to_more_than_one_stack() {
        let mut layout = sample();
        layout.merge("projects", "downloads");
        layout.stacks.push(layout.stacks[0].clone());
        assert_eq!(
            layout.validate(),
            Err("invalid or repeated tab: downloads".into())
        );
    }
}

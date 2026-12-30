use super::*;
use std::ffi::OsString;
use std::path::Path;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR, VK_RIGHT, VK_UP,
};

impl App {
    pub(super) fn request_frame(&mut self) {
        if !self.frame_pending
            && let Some(clock) = &self.frame_clock
        {
            self.frame_pending = true;
            clock.request();
        }
    }

    pub(super) fn scroll_wheel(&mut self, hwnd: HWND, delta: i16) {
        if let Some(index) = self.index(hwnd)
            && let Some(scene) = window::scene(hwnd).filter(|scene| scene.compact.is_none())
        {
            let bounds = self.panels[index].full;
            let max = scene.max_scroll(bounds);
            if max == 0 || delta == 0 {
                return;
            }
            let animate = self.look.animations();
            let id = &scene.tabs[scene.active].id;
            self.scroll.entry(id.clone()).or_default().by(
                scene.wheel_distance(bounds, delta),
                max,
                animate,
            );
            if self.update_scroll(index, 0., true, animate) {
                self.request_frame();
            }
        }
    }

    pub(super) fn drag_scrollbar(&mut self, hwnd: HWND, y: i32) {
        let Some(drag) = &mut self.scroll_drag else {
            return;
        };
        if drag.hwnd != hwnd || drag.last_y == Some(y) {
            return;
        }
        drag.last_y = Some(y);
        let grab = drag.grab;
        if let Some(index) = self.index(hwnd)
            && let Some(scene) = window::scene(hwnd)
            && let Some(bar) = scene.scrollbar(view::client(hwnd))
        {
            let id = &scene.tabs[scene.active].id;
            self.scroll
                .entry(id.clone())
                .or_default()
                .jump(bar.offset_at(y - grab), bar.limit);
            self.update_scroll(index, 0., true, false);
        }
    }

    pub(super) fn update_scroll(
        &mut self,
        index: usize,
        time: f32,
        hovered: bool,
        animate: bool,
    ) -> bool {
        let panel = &self.panels[index];
        let Some(scene) = window::scene(panel.hwnd) else {
            return false;
        };
        let max = scene.max_scroll(panel.full);
        let visible =
            (hovered || self.interaction.always_show_scrollbars) && panel.progress == 1. && max > 0;
        let id = &scene.tabs[scene.active].id;
        let (offset, advancing) = self.scroll.get_mut(id).map_or((0, false), |scroll| {
            let advancing = scroll.advance(time.min(0.05), max, animate);
            (scroll.pixels(), advancing)
        });
        let opacity = fade(scene.scroll.get().opacity, visible, time, animate);
        let next = ScrollFrame {
            offset,
            visible,
            opacity,
        };
        if scene.scroll.replace(next) != next {
            window::repaint(panel.hwnd);
        }
        advancing || opacity != if visible { 255 } else { 0 }
    }

    pub(super) fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        self.sync_visibility();
    }

    pub(super) fn sync_visibility(&mut self) {
        // SAFETY: These windows belong to the fence UI thread. Hide their backdrop together
        // with the foreground so the desktop is left clear.
        unsafe {
            for panel in &self.panels {
                let visible = self.is_visible(&panel.id);
                for hwnd in std::iter::once(panel.hwnd)
                    .chain(panel.backdrop.as_ref().map(glass::Backdrop::hwnd))
                {
                    if IsWindowVisible(hwnd).as_bool() != visible {
                        let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
                    }
                }
            }
        }
        self.anchor();
        self.refresh_desktop_icons();
    }

    pub(super) fn peek(&mut self) -> Result<(), String> {
        let app = &*self;
        let paths = app
            .layout
            .zones
            .iter()
            .filter_map(|zone| {
                let source = app.source(zone)?;
                Some((
                    matches!(&source, Source::Files(_)),
                    app.folders.get(&source)?,
                ))
            })
            .flat_map(|(group, folder)| {
                folder.entries.iter().filter(move |entry| {
                    app.interaction.show_hidden_files || !app.entry_is_hidden(group, entry)
                })
            })
            .map(|entry| &entry.path);
        let paths = organize::references(paths);
        let hidden = self.hidden;
        self.peeking = true;
        self.set_hidden(false);
        self.peek_order(true);
        let path = interface::find(&self.look, paths);
        self.peek_order(false);
        self.peeking = false;
        self.set_hidden(hidden);
        if let Some(path) = path {
            self.action(self.control, Action::Explorer(path))?;
        }
        Ok(())
    }

    pub(super) fn tick_tab_hover(
        &mut self,
        now: Instant,
        point: POINT,
        under: HWND,
    ) -> Result<(), String> {
        let candidate = if self.interaction.switch_tabs_on_hover
            && self.drag.is_none()
            && self.reference_drag.is_none()
            && self.scroll_drag.is_none()
            && self.marquee.is_none()
            && self.editor.is_none()
        {
            match self.hit(under, window::local(under, point)) {
                Some((Hit::Tab(tab), scene)) if scene.active != tab => {
                    Some(scene.tabs[tab].id.clone())
                }
                _ => None,
            }
        } else {
            None
        };
        let Some(id) = candidate else {
            self.tab_hover = None;
            return Ok(());
        };
        if let Some((hwnd, tab, started)) = &self.tab_hover
            && *hwnd == under
            && *tab == id
        {
            if now.duration_since(*started) >= Duration::from_millis(330) {
                self.tab_hover = None;
                self.action(under, Action::Tab(id))?;
            }
        } else {
            self.tab_hover = Some((under, id, now));
        }
        Ok(())
    }

    fn peek_order(&self, raise: bool) {
        // SAFETY: Position only windows that this thread owns, without activating or resizing.
        unsafe {
            for panel in &self.panels {
                if !self.on_desktop(&panel.id) {
                    continue;
                }
                for hwnd in panel
                    .backdrop
                    .as_ref()
                    .map(glass::Backdrop::hwnd)
                    .into_iter()
                    .chain([panel.hwnd])
                {
                    let _ = SetWindowPos(
                        hwnd,
                        Some(if raise { HWND_TOPMOST } else { HWND_NOTOPMOST }),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
        }
    }

    pub(super) fn portal_visit(
        &mut self,
        hwnd: HWND,
        visit: impl FnOnce(&mut FolderHistory),
    ) -> bool {
        let Some(index) = self.index(hwnd) else {
            return false;
        };
        let id = self.active(&self.panels[index].id).to_owned();
        let Some(Zone {
            content: ZoneContent::Folder { path },
            ..
        }) = self.layout.zone(&id)
        else {
            return false;
        };
        let root = path.clone();
        let history = self
            .portals
            .entry(id.clone())
            .or_insert_with(|| FolderHistory::new(root.clone()));
        if history.root() != root {
            *history = FolderHistory::new(root);
        }
        visit(history);
        self.scroll.remove(&id);
        self.refresh_folders();
        self.draw(index);
        true
    }

    pub(super) fn key(&mut self, hwnd: HWND, key: window::Key) -> Result<(), String> {
        match key {
            window::Key::Undo => self.undo(),
            window::Key::Redo => self.redo(),
            window::Key::Filter => self.action(hwnd, Action::Filter),
            window::Key::Rename => {
                let paths = window::scene(hwnd)
                    .filter(|scene| scene.compact.is_none())
                    .map_or_else(Vec::new, |scene| scene.selected_paths());
                match paths.as_slice() {
                    [] => self.action(hwnd, Action::Rename),
                    [path] => self.action(hwnd, Action::RenameItem(path.clone())),
                    _ => Ok(()),
                }
            }
            window::Key::NextFence(back) => {
                let mut visible: Vec<_> = self
                    .panels
                    .iter()
                    .filter(|panel| self.is_visible(&panel.id))
                    .collect();
                visible.sort_by_key(|panel| (panel.full.y, panel.full.x));
                if let Some(index) = visible.iter().position(|panel| panel.hwnd == hwnd) {
                    let count = visible.len();
                    let target = visible[(index + if back { count - 1 } else { 1 }) % count];
                    window::focus(target.hwnd);
                }
                Ok(())
            }
            window::Key::Backspace => {
                if let Some(scene) = window::scene(hwnd)
                    && let Some(query) = self.filters.get_mut(&scene.tabs[scene.active].id)
                    && query.pop().is_some()
                {
                    if let Some(index) = self.index(hwnd) {
                        self.refresh_typed_filter(index);
                    }
                    return Ok(());
                }
                self.action(hwnd, Action::Navigate(Navigate::Up))
            }
            window::Key::Properties => {
                if let Some(path) =
                    window::scene(hwnd).and_then(|scene| scene.selected_paths().into_iter().next())
                {
                    self.action(hwnd, Action::ItemProperties(path))?;
                }
                Ok(())
            }
            window::Key::ContextForSelection => {
                if let Some(scene) = window::scene(hwnd) {
                    let (x, y) = scene.keyboard_menu_point(view::client(hwnd));
                    self.context(hwnd, window::screen(hwnd, POINT { x, y }))?;
                    self.anchor();
                }
                Ok(())
            }
            window::Key::CopySelection => {
                if let Some(scene) = window::scene(hwnd).filter(|scene| scene.compact.is_none()) {
                    self.action(hwnd, Action::CopyItems(scene.selected_paths()))?;
                }
                Ok(())
            }
            window::Key::PasteReferences => self.action(hwnd, Action::PasteReferences),
            window::Key::RecycleSelection => {
                if let Some(scene) = window::scene(hwnd).filter(|scene| scene.compact.is_none()) {
                    return self.action(hwnd, Action::RecycleItems(scene.selected_paths()));
                }
                Ok(())
            }
            window::Key::Escape => {
                if self.drawing.is_some()
                    || self.drag.is_some()
                    || self.scroll_drag.is_some()
                    || self.reference_drag.is_some()
                    || self.marquee.is_some()
                {
                    self.handle(Event::Cancel(hwnd))?;
                } else if !self.selected_fences.is_empty() {
                    self.clear_fence_selection();
                } else if let Some(scene) = window::scene(hwnd) {
                    let id = scene.tabs[scene.active].id.as_str();
                    if self.filters.remove(id).is_some() {
                        self.scroll.remove(id);
                        if let Some(index) = self.index(hwnd) {
                            self.draw(index);
                        }
                    } else {
                        scene.selection.borrow_mut().clear();
                        window::repaint(hwnd);
                    }
                }
                Ok(())
            }
            window::Key::SelectAll
            | window::Key::OpenSelection
            | window::Key::PreviewSelection
            | window::Key::ToggleSelection
            | window::Key::MoveSelection(..) => self.file_key(hwnd, key),
            window::Key::Back => self.action(hwnd, Action::Navigate(Navigate::Back)),
            window::Key::Forward => self.action(hwnd, Action::Navigate(Navigate::Forward)),
            window::Key::Up => self.action(hwnd, Action::Navigate(Navigate::Up)),
            window::Key::Cycle(back) => {
                if let Some(scene) = window::scene(hwnd)
                    && scene.tabs.len() > 1
                {
                    let n = scene.tabs.len();
                    let next = (scene.active + if back { n - 1 } else { 1 }) % n;
                    self.action(hwnd, Action::Tab(scene.tabs[next].id.clone()))?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn select_fences(&mut self, area: Bounds) {
        let selected = self
            .panels
            .iter()
            .filter(|panel| {
                self.is_visible(&panel.id)
                    && area.width > 0
                    && area.height > 0
                    && area.x < panel.shown.right()
                    && area.right() > panel.shown.x
                    && area.y < panel.shown.bottom()
                    && area.bottom() > panel.shown.y
            })
            .map(|panel| panel.id.clone())
            .collect();
        self.set_fence_selection(selected);
    }

    pub(super) fn clear_fence_selection(&mut self) {
        self.set_fence_selection(HashSet::new());
    }

    fn set_fence_selection(&mut self, selected: HashSet<String>) {
        let previous = std::mem::replace(&mut self.selected_fences, selected);
        for index in 0..self.panels.len() {
            let id = &self.panels[index].id;
            if previous.contains(id) != self.selected_fences.contains(id) {
                self.draw(index);
            }
        }
    }

    pub(super) fn move_fence_selection(
        &mut self,
        members: &[(HWND, Bounds)],
        dx: i32,
        dy: i32,
        point: POINT,
    ) {
        let first = members[0].1;
        let extent = members.iter().fold(first, |all, (_, bounds)| {
            let x = all.x.min(bounds.x);
            let y = all.y.min(bounds.y);
            Bounds {
                x,
                y,
                width: x.abs_diff(all.right().max(bounds.right())),
                height: y.abs_diff(all.bottom().max(bounds.bottom())),
            }
        });
        let area = system::work_at(point);
        let proposed = Bounds {
            x: extent.x.saturating_add(dx),
            y: extent.y.saturating_add(dy),
            ..extent
        };
        let bounded = proposed.fitted(area);
        let dx = if extent.width <= area.width {
            bounded.x.saturating_sub(extent.x)
        } else {
            dx
        };
        let dy = if extent.height <= area.height {
            bounded.y.saturating_sub(extent.y)
        } else {
            dy
        };
        let next = |original: Bounds| Bounds {
            x: original.x.saturating_add(dx),
            y: original.y.saturating_add(dy),
            ..original
        };
        let settings = self.layout.appearance().snapping;
        if !settings.allow_overlap {
            let positions: Vec<_> = members
                .iter()
                .map(|(hwnd, original)| (*hwnd, next(*original)))
                .collect();
            if self.group_crosses_fences(&positions, settings.gap) {
                return;
            }
        }
        for &(hwnd, original) in members {
            let bounds = next(original);
            let Some(index) = self.index(hwnd) else {
                continue;
            };
            let panel = &mut self.panels[index];
            let compact = panel.compact().is_some();
            if panel.full == bounds && panel.open && panel.edge.is_none() {
                continue;
            }
            panel.full = bounds;
            panel.open = true;
            panel.progress = 1.;
            panel.edge = None;
            panel.shown = panel.full;
            panel.place();
            if compact {
                self.draw(index);
            }
        }
    }

    pub(super) fn finish_fence_selection(
        &mut self,
        drag: Drag,
        commit: bool,
    ) -> Result<(), String> {
        let settings = self.layout.appearance().snapping;
        let docking = settings.monitor_edges && !override_snap();
        let members: Vec<_> = std::iter::once((drag.hwnd, drag.base))
            .chain(drag.companions)
            .collect();
        let commit = commit
            && (settings.allow_overlap || {
                let positions: Vec<_> = members
                    .iter()
                    .map(|(hwnd, original)| {
                        let fitted = self.index(*hwnd).map_or(*original, |index| {
                            let panel = &self.panels[index];
                            place_zone(panel.full, None, system::work_for(panel.full), panel.dpi)
                        });
                        (*hwnd, fitted)
                    })
                    .collect();
                let new_overlap = positions.iter().enumerate().any(|(i, (_, first))| {
                    positions[..i].iter().enumerate().any(|(j, (_, second))| {
                        first.overlaps(*second, 0) && !members[i].1.overlaps(members[j].1, 0)
                    })
                });
                !new_overlap && !self.group_crosses_fences(&positions, settings.gap)
            });
        for (hwnd, original) in members {
            let Some(index) = self.index(hwnd) else {
                continue;
            };
            let panel = &mut self.panels[index];
            let zone = self.layout.zone_mut(&panel.id).expect("panel owner");
            let bounds = if commit { panel.full } else { original };
            let area = system::work_for(bounds);
            let fitted = place_zone(bounds, None, area, panel.dpi);
            if commit {
                let edge = docking.then(|| fitted.snapped(area, 0)).flatten();
                if edge != zone.dock {
                    zone.dock_open = false;
                }
                zone.dock = edge;
                zone.bounds.x = fitted.x;
                zone.bounds.y = fitted.y;
            }
            panel.full = place_zone(bounds, zone.dock, area, panel.dpi);
            panel.edge = zone.dock;
            panel.dock_open = zone.dock_open;
            panel.open = panel.roll_edge().is_none();
            panel.armed = false;
            panel.hover_started = None;
            panel.hover_lost = None;
            panel.progress = if panel.open { 1. } else { 0. };
            panel.shown = tween(panel.strip(), panel.full, panel.progress);
            panel.place();
            self.draw(index);
        }
        self.anchor();
        if commit {
            self.save()?;
        }
        Ok(())
    }

    fn group_crosses_fences(&self, positions: &[(HWND, Bounds)], gap: u32) -> bool {
        self.panels.iter().any(|panel| {
            !positions.iter().any(|(hwnd, _)| *hwnd == panel.hwnd)
                && self.is_visible(&panel.id)
                && positions
                    .iter()
                    .any(|(_, bounds)| bounds.overlaps(panel.shown, px(gap.min(32), panel.dpi)))
        })
    }

    pub(super) fn type_filter(&mut self, hwnd: HWND, unit: u16) {
        if !self.interaction.type_to_filter {
            return;
        }
        let Some(index) = self.index(hwnd) else {
            return;
        };
        let Some(scene) =
            window::scene(hwnd).filter(|scene| scene.widget.is_none() && scene.compact.is_none())
        else {
            return;
        };
        let id = &scene.tabs[scene.active].id;
        if (0xd800..=0xdbff).contains(&unit) {
            self.pending_char = Some((hwnd, unit));
            return;
        }
        let high = self.pending_char.take().filter(|(owner, _)| *owner == hwnd);
        let code = if (0xdc00..=0xdfff).contains(&unit) {
            high.and_then(|(_, high)| char::decode_utf16([high, unit]).next()?.ok())
        } else {
            char::from_u32(u32::from(unit))
        };
        let Some(code) = code else {
            return;
        };
        if code.is_whitespace() && self.filters.get(id).is_none_or(String::is_empty) {
            return;
        }
        self.filters.entry(id.clone()).or_default().push(code);
        self.refresh_typed_filter(index);
    }

    fn refresh_typed_filter(&mut self, index: usize) {
        let hwnd = self.panels[index].hwnd;
        let id = self.active(&self.panels[index].id).to_owned();
        if self.filters.get(&id).is_some_and(String::is_empty) {
            self.filters.remove(&id);
        }
        self.scroll.remove(&id);
        self.draw(index);
        if let Some(scene) = window::scene(hwnd) {
            let mut selection = scene.selection.borrow_mut();
            if let Some(path) = scene.paths.first() {
                selection.only(path);
            } else {
                selection.clear();
            }
        }
    }

    fn file_key(&mut self, hwnd: HWND, key: window::Key) -> Result<(), String> {
        let (Some(index), Some(scene)) = (self.index(hwnd), window::scene(hwnd)) else {
            return Ok(());
        };
        if scene.compact.is_some() || scene.paths.is_empty() {
            return Ok(());
        }
        let mut selection = scene.selection.borrow_mut();
        let cursor = selection
            .focus
            .as_ref()
            .and_then(|path| scene.paths.iter().position(|item| item == path));
        match key {
            window::Key::SelectAll => {
                selection.files = scene.paths.iter().cloned().collect();
                selection.changed();
            }
            window::Key::ToggleSelection => {
                if let Some(path) = cursor.map(|i| scene.paths[i].clone()) {
                    if !selection.files.remove(&path) {
                        selection.files.insert(path);
                    }
                    selection.changed();
                }
            }
            window::Key::OpenSelection => {
                let path = cursor
                    .map(|i| &scene.paths[i])
                    .filter(|path| selection.files.contains(*path))
                    .or_else(|| {
                        scene
                            .paths
                            .iter()
                            .find(|path| selection.files.contains(*path))
                    })
                    .cloned();
                drop(selection);
                if let Some(path) = path {
                    return self.action(hwnd, Action::Open(path));
                }
                return Ok(());
            }
            window::Key::PreviewSelection => {
                if self
                    .filters
                    .get(&scene.tabs[scene.active].id)
                    .is_some_and(|filter| !filter.is_empty())
                {
                    return Ok(());
                }
                if let Some(path) = cursor.map(|i| scene.paths[i].clone()).or_else(|| {
                    scene
                        .paths
                        .iter()
                        .find(|path| selection.files.contains(*path))
                        .cloned()
                }) {
                    if selection.files.contains(&path) {
                        preview::toggle(path);
                    } else {
                        selection.only(&path);
                    }
                }
            }
            window::Key::MoveSelection(key, modifiers) => {
                let bounds = self.panels[index].full;
                let (_, page) = scene.cursor_grid(bounds);
                let last = scene.paths.len() - 1;
                let next = match (key, cursor) {
                    (VK_END, _) => last,
                    (VK_HOME, _) | (_, None) => 0,
                    (VK_LEFT, Some(i)) => i.saturating_sub(1),
                    (VK_RIGHT, Some(i)) => (i + 1).min(last),
                    (VK_UP, Some(i)) => scene.adjacent_row(bounds.width, i, false),
                    (VK_DOWN, Some(i)) => scene.adjacent_row(bounds.width, i, true),
                    (VK_PRIOR, Some(i)) => i.saturating_sub(page),
                    (VK_NEXT, Some(i)) => (i + page).min(last),
                    _ => return Ok(()),
                };
                selection.cursor(&scene.paths, next, modifiers);
                drop(selection);
                let offset =
                    scene.scroll.get().offset as f32 + scene.item_scroll_delta(bounds, next);
                self.scroll
                    .entry(scene.tabs[scene.active].id.clone())
                    .or_default()
                    .jump(offset, scene.max_scroll(bounds));
                self.update_scroll(index, 0., scene.scroll.get().visible, false);
                window::repaint(hwnd);
                return Ok(());
            }
            _ => {}
        }
        window::repaint(hwnd);
        Ok(())
    }

    pub(super) fn move_marquee(&mut self, hwnd: HWND, point: POINT) {
        if let Some(band) = &self.marquee
            && let Some(scene) = window::scene(hwnd)
        {
            let bounds = view::client(hwnd);
            let viewport = scene.viewport(bounds);
            let current = POINT {
                x: point.x.clamp(viewport.x, viewport.right()),
                y: point.y.clamp(viewport.y, viewport.bottom()),
            };
            let rect = rectangle(band.start, current);
            if rect.width.max(rect.height) >= 4 && rect.width > 0 && rect.height > 0 {
                let items = scene.band_paths(bounds, rect);
                scene
                    .selection
                    .borrow_mut()
                    .marquee(rect, &band.base, items, band.modifiers);
                window::repaint(hwnd);
            } else {
                let mut selection = scene.selection.borrow_mut();
                if selection.marquee.take().is_some() {
                    selection.files.clone_from(&band.base);
                    selection.changed();
                    window::repaint(hwnd);
                }
            }
        }
    }

    pub(super) fn end_marquee(&mut self, hwnd: HWND) {
        self.marquee = None;
        if let Some(scene) = window::scene(hwnd) {
            let mut selection = scene.selection.borrow_mut();
            selection.marquee = None;
            selection.changed();
            window::repaint(hwnd);
        }
        window::release(hwnd);
    }

    pub(super) fn smart(&mut self, hwnd: HWND, preset: SmartPreset) -> Result<(), String> {
        let Some(root) = system::pick_folder(hwnd) else {
            return Ok(());
        };
        let (title, filter) = match preset {
            SmartPreset::Recent => (
                "Recent files",
                Filter {
                    days: Some(7),
                    ..Filter::default()
                },
            ),
            SmartPreset::Large => (
                "Large files",
                Filter {
                    min_bytes: Some(1 << 30),
                    ..Filter::default()
                },
            ),
            SmartPreset::Images => (
                "Images",
                Filter {
                    extensions: ["png", "jpg", "jpeg", "webp", "heic", "gif", "bmp", "svg"]
                        .map(str::to_owned)
                        .to_vec(),
                    ..Filter::default()
                },
            ),
            SmartPreset::Pdf => (
                "PDF documents",
                Filter {
                    extensions: vec!["pdf".into()],
                    ..Filter::default()
                },
            ),
            SmartPreset::Custom => ("Smart fence", Filter::default()),
        };
        let search = Self::default_smart_search(root, filter);
        let (title, search) = if matches!(preset, SmartPreset::Custom) {
            let Some(edited) = self.smart_editor(title, &search)? else {
                return Ok(());
            };
            edited
        } else {
            (title.into(), search)
        };
        self.new_zone(
            cursor(),
            None,
            ZoneContent::Smart { search },
            Some(title),
            true,
        )
    }

    pub(super) fn add_rule(
        &mut self,
        hwnd: HWND,
        target: &str,
        sample: Option<&Path>,
    ) -> Result<(), String> {
        let (source, filter) = if let Some(sample) = sample {
            let Some(source) = sample.parent() else {
                return Ok(());
            };
            let Some(ext) = sample.extension() else {
                return Ok(());
            };
            (
                source.to_owned(),
                Filter {
                    extensions: vec![ext.to_string_lossy().into_owned()],
                    ..Filter::default()
                },
            )
        } else {
            let Some(source) = system::pick_folder(hwnd) else {
                return Ok(());
            };
            (source, Filter::default())
        };
        let mut rule = Rule {
            source,
            target: target.into(),
            filter,
        };
        if sample.is_none() {
            let Some(edited) = self.rule_editor(&rule)? else {
                return Ok(());
            };
            rule = edited;
        }
        if !self.layout.rules.contains(&rule) {
            self.layout.rules.insert(0, rule);
        }
        self.update_assignments();
        self.reconcile()?;
        self.save()
    }

    pub(super) fn snapshot(&mut self, hwnd: HWND, save: bool) -> Result<(), String> {
        let directory = self.path.with_file_name("snapshots");
        if save {
            let suggested = format!(
                "Layout {}",
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
            );
            let Some(text) = interface::text(
                &self.look,
                "Save layout snapshot",
                suggested,
                "Snapshot name",
                false,
            ) else {
                return Ok(());
            };
            let name = text.trim();
            if name.is_empty()
                || name.len() > 80
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            {
                return Err(
                    "Use letters, numbers, spaces, hyphens or underscores for the snapshot name."
                        .into(),
                );
            }
            std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
            let path = directory.join(format!("{name}.json"));
            if path.exists() {
                return Err("A snapshot with that name already exists.".into());
            }
            return system::save(&path, &self.layout);
        }
        let mut snapshots = Vec::new();
        if let Ok(files) = std::fs::read_dir(&directory) {
            for path in files
                .filter_map(Result::ok)
                .map(|file| file.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            {
                if let Some(name) = path.file_stem() {
                    snapshots.push((name.to_string_lossy().into_owned(), path));
                }
            }
        }
        snapshots.sort_by(|a, b| a.0.cmp(&b.0));
        if snapshots.is_empty() {
            return Err("There are no saved snapshots.".into());
        }
        let rows = snapshots
            .into_iter()
            .map(|(name, path)| Row::item(name, Mark::Reset, path))
            .collect();
        if let Some(path) = self.menu(hwnd, cursor(), rows) {
            let mut snapshot = system::read_copy(&path)?;
            snapshot.appearance = self.layout.appearance.clone();
            self.record_restore(snapshot)?;
        }
        Ok(())
    }

    pub(super) fn fit(&mut self, index: usize) -> Result<(), String> {
        let panel = &mut self.panels[index];
        let Some(zone) = self.layout.zone_mut(&panel.id).filter(|zone| !zone.locked) else {
            return Ok(());
        };
        let Some(scene) = window::scene(panel.hwnd) else {
            return Ok(());
        };
        let area = system::work_for(panel.full);
        let wanted = Bounds {
            height: scene.fit_height(panel.full.width),
            ..panel.full
        };
        let full = place_zone(wanted, panel.edge, area, panel.dpi);
        panel.full = full;
        panel.shown = tween(panel.strip(), full, panel.progress);
        panel.place();
        zone.bounds = full;
        self.draw(index);
        self.save()
    }

    pub(super) fn import(&mut self, hwnd: HWND) -> Result<(), String> {
        let Some(path) = system::pick_import(hwnd) else {
            return Ok(());
        };
        let layout = system::read_copy(&path)?;
        self.record_restore(layout)
    }

    fn record_restore(&mut self, layout: Layout) -> Result<(), String> {
        let previous = self.layout.clone();
        system::save(&self.path, &layout)?;
        self.push_undo(previous, None);
        self.redo.clear();
        self.load_layout_state(layout)
    }

    pub(super) fn rename_item(&mut self, path: PathBuf) -> Result<(), String> {
        let directory = paths::shortcut_extension(&path).is_some() && path.is_dir();
        let Some(name) = paths::item_display_name(&path, directory).to_str() else {
            return Err("This file name cannot be edited.".into());
        };
        if let Some(value) = interface::text(
            &self.look,
            "Rename file or folder",
            name.to_owned(),
            "File name",
            false,
        ) {
            self.commit_file_rename(&path, &value)?;
        }
        Ok(())
    }

    pub(super) fn commit_file_rename(&mut self, path: &Path, name: &str) -> Result<(), String> {
        if !paths::usable(path) {
            return Err("The file needs an absolute filesystem path.".into());
        }
        if name.is_empty()
            || name.ends_with([' ', '.'])
            || name
                .chars()
                .any(|ch| ch.is_control() || "<>:\"/\\|?*".contains(ch))
        {
            return Err("Enter a valid Windows file name.".into());
        }
        let Some(parent) = path.parent().filter(|_| path.file_name().is_some()) else {
            return Err("This file cannot be renamed.".into());
        };
        let mut filename = OsString::from(name);
        if let Some(extension) = paths::shortcut_extension(path).filter(|_| !path.is_dir()) {
            filename.push(".");
            filename.push(extension);
        }
        let destination = parent.join(filename);
        if destination == path {
            return Ok(());
        }
        let mut layout = self.layout.clone();
        layout.remap_path(path, &destination);
        self.persist_change(&layout, Some((path, &destination)))?;
        self.push_undo(self.layout.clone(), Some((path.to_owned(), destination)));
        self.redo.clear();
        self.load_layout_state(layout)
    }

    pub(super) fn open_folder_tab(&mut self, hwnd: HWND, path: PathBuf) -> Result<(), String> {
        let Some(index) = self.index(hwnd).filter(|_| path.is_dir()) else {
            return Ok(());
        };
        let owner = self.panels[index].id.clone();
        let bounds = self.layout.zone(&owner).expect("panel owner").bounds;
        let id = self.next_fence_id();
        let title = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        self.append_zone(
            id.clone(),
            title,
            bounds,
            None,
            ZoneContent::Folder { path },
        );
        self.layout.merge(&id, &owner);
        self.layout.select(&id);
        self.reconcile()?;
        self.save()
    }

    pub(super) fn display_menu() -> Option<Row<Action>> {
        let displays = system::work_areas();
        let label = |index: usize, area: Bounds| {
            format!(
                "Display {} ({} × {}, {}, {})",
                index + 1,
                area.width,
                area.height,
                area.x,
                area.y
            )
        };
        let groups = displays
            .iter()
            .enumerate()
            .filter_map(|(index, &first)| {
                let targets = displays
                    .iter()
                    .enumerate()
                    .skip(index + 1)
                    .map(|(target, &other)| {
                        Row::item(
                            label(target, other),
                            Mark::Stack,
                            Action::SwapDisplays(first, other),
                        )
                    })
                    .collect::<Vec<_>>();
                (!targets.is_empty()).then(|| Row::group(label(index, first), Mark::Stack, targets))
            })
            .collect::<Vec<_>>();
        (!groups.is_empty()).then(|| Row::group("Swap display layouts", Mark::Stack, groups))
    }

    pub(super) fn swap_displays(&mut self, first: Bounds, second: Bounds) -> Result<(), String> {
        let mut layout = self.layout.clone();
        for zone in &mut layout.zones {
            let source = system::work_for(zone.bounds);
            let target = if source == first {
                second
            } else if source == second {
                first
            } else {
                continue;
            };
            let bounds = zone.bounds.transfer(source, target);
            zone.bounds = zone.dock.map_or(bounds, |edge| edge.anchor(bounds, target));
        }
        if layout != self.layout {
            self.record_restore(layout)?;
        }
        Ok(())
    }

    pub(super) fn display_profile(&mut self, hwnd: HWND, save: bool) -> Result<(), String> {
        let mut displays = system::work_areas();
        if displays.is_empty() {
            return Err("Windows did not report any connected displays.".into());
        }
        displays.sort_by_key(|area| (area.x, area.y, area.width, area.height));
        let mut fingerprint = 0xcbf29ce484222325u64;
        for area in displays {
            let center = POINT {
                x: area.x.saturating_add_unsigned(area.width / 2),
                y: area.y.saturating_add_unsigned(area.height / 2),
            };
            let coordinates = [
                area.x.to_le_bytes(),
                area.y.to_le_bytes(),
                area.width.to_le_bytes(),
                area.height.to_le_bytes(),
                system::dpi_at(center).to_le_bytes(),
            ];
            for byte in coordinates.into_iter().flatten() {
                fingerprint = (fingerprint ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        }
        let file = self
            .path
            .with_file_name("display-profiles")
            .join(format!("{fingerprint:016x}.json"));
        if save {
            if file.is_file() {
                let rows = vec![Row::item(
                    "Replace the saved layout for these displays",
                    Mark::Reset,
                    (),
                )];
                if self.menu(hwnd, cursor(), rows).is_none() {
                    return Ok(());
                }
            }
            system::save(&file, &self.layout)
        } else {
            if !file.is_file() {
                return Err("There is no saved layout for these displays.".into());
            }
            let mut profile = system::read_copy(&file)?;
            profile.appearance = self.layout.appearance.clone();
            if profile != self.layout {
                self.record_restore(profile)?;
            }
            Ok(())
        }
    }

    pub(super) fn zoom(&mut self, hwnd: HWND, delta: i16) -> Result<(), String> {
        let Some(index) = self.index(hwnd) else {
            return Ok(());
        };
        let owner = &self.panels[index].id;
        if self.layout.zone(owner).is_some_and(|zone| zone.locked) {
            return Ok(());
        }
        let id = self.active(owner).to_owned();
        let zone = self.layout.zone_mut(&id).expect("active fence");
        if zone.style.item_view != ItemView::Grid || delta == 0 {
            return Ok(());
        }
        let size = i32::from(zone.style.icon_size.unwrap_or(40));
        zone.style.icon_size = Some((size + i32::from(delta.signum()) * 4).clamp(24, 96) as u16);
        self.draw(index);
        self.save()
    }

    pub(super) fn toggle_note_line(&mut self, index: usize, line: usize) -> Result<(), String> {
        let id = self.active(&self.panels[index].id).to_owned();
        let Some(Zone {
            content: ZoneContent::Note { text },
            ..
        }) = self.layout.zone_mut(&id)
        else {
            return Ok(());
        };
        let mut lines: Vec<_> = text.split('\n').map(str::to_owned).collect();
        let Some(row) = lines.get_mut(line) else {
            return Ok(());
        };
        if row.starts_with("[ ]") {
            row.replace_range(..3, "[x]");
        } else if row.starts_with("[x]") {
            row.replace_range(..3, "[ ]");
        } else {
            return Ok(());
        }
        *text = lines.join("\n");
        self.draw(index);
        self.save()
    }
}

pub(super) fn override_snap() -> bool {
    // SAFETY: Queries the Alt modifier during a drag.
    unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) < 0 }
}

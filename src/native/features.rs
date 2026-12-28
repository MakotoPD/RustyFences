use super::*;
use std::path::Path;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU;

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
        let visible = hovered && panel.progress == 1. && max > 0;
        let id = &scene.tabs[scene.active].id;
        let (offset, advancing) = self.scroll.get_mut(id).map_or((0, false), |scroll| {
            let advancing = scroll.advance(time.min(0.05), max, animate);
            (scroll.pixels(), advancing)
        });
        let next = ScrollFrame { offset, visible };
        if scene.scroll.replace(next) != next {
            window::repaint(panel.hwnd);
        }
        advancing
    }

    pub(super) fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        // SAFETY: These windows belong to the fence UI thread. Hide their backdrop together
        // with the foreground so the desktop is left clear.
        unsafe {
            for panel in &self.panels {
                let visible = self.is_visible(&panel.id);
                for hwnd in std::iter::once(panel.hwnd)
                    .chain(panel.backdrop.as_ref().map(glass::Backdrop::hwnd))
                {
                    let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
                }
            }
        }
        self.anchor();
    }

    pub(super) fn peek(&mut self) -> Result<(), String> {
        let paths = self.layout.zones.iter().flat_map(|zone| {
            let mut paths = Vec::new();
            if let ZoneContent::Group { items } = &zone.content {
                paths.extend(items);
                paths.extend(self.assignments.get(&zone.id).into_iter().flatten());
            }
            if let Some(source) = self.source(zone)
                && let Some(folder) = self.folders.get(&source)
            {
                paths.extend(folder.entries.iter().map(|entry| &entry.path));
            }
            paths
        });
        let paths = organize::references(paths);
        let hidden = self.hidden;
        self.set_hidden(false);
        self.peeking = true;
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
            window::Key::Rename => self.action(hwnd, Action::Rename),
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
            SmartPreset::Custom => {
                let Some(filter) = self.choose_filter(hwnd)? else {
                    return Ok(());
                };
                ("Smart fence", filter)
            }
        };
        self.new_zone(
            cursor(),
            None,
            ZoneContent::Smart {
                search: SmartSearch {
                    root,
                    recursive: true,
                    filter,
                },
            },
            Some(title.into()),
            true,
        )
    }

    fn choose_filter(&self, hwnd: HWND) -> Result<Option<Filter>, String> {
        let keys = [
            "Name contains",
            "Extensions",
            "Wildcard",
            "Minimum size in MB",
            "Modified or created in the last days",
        ];
        let rows = keys
            .into_iter()
            .enumerate()
            .map(|(i, label)| Row::item(label, Mark::Sort, i))
            .collect();
        let Some(item) = self.menu(hwnd, cursor(), rows) else {
            return Ok(None);
        };
        let hints = ["Invoice", "pdf, docx", "invoice-*.pdf", "100", "7"];
        let Some(text) = interface::text(&self.look, keys[item], String::new(), hints[item], false)
        else {
            return Ok(None);
        };
        let value = text.trim();
        if value.is_empty() {
            return Ok(None);
        }
        let mut filter = Filter::default();
        match item {
            0 => filter.name = value.into(),
            1 => {
                filter.extensions = value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            2 => filter.wildcard = value.into(),
            3 => {
                filter.min_bytes = value
                    .parse::<u64>()
                    .ok()
                    .and_then(|mb| mb.checked_mul(1 << 20))
            }
            _ => filter.days = value.parse::<u32>().ok(),
        }
        if !filter.valid() || filter == Filter::default() {
            return Err("Enter a valid sorting condition.".into());
        }
        Ok(Some(filter))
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
            let Some(filter) = self.choose_filter(hwnd)? else {
                return Ok(());
            };
            (source, filter)
        };
        let rule = Rule {
            source,
            target: target.into(),
            filter,
        };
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
            if self.undo.len() == 20 {
                self.undo.pop_front();
            }
            self.undo.push_back(self.layout.clone());
            self.redo.clear();
            self.restore(snapshot)?;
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
        if self.undo.len() == 20 {
            self.undo.pop_front();
        }
        self.undo.push_back(self.layout.clone());
        self.redo.clear();
        self.restore(layout)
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

use super::*;

impl App {
    pub(super) fn context(&mut self, hwnd: HWND, point: POINT) -> Result<(), String> {
        let Some(index) = self.index(hwnd) else {
            return Ok(());
        };
        let Some((hit, scene)) = self.hit(hwnd, window::local(hwnd, point)) else {
            return Ok(());
        };
        let style = scene.style;
        let mut rows = Vec::new();
        if let Hit::Item(item) = hit {
            let path = scene.paths[item].clone();
            {
                let mut selection = scene.selection.borrow_mut();
                if !selection.files.contains(&path) {
                    selection.only(&path);
                    window::repaint(hwnd);
                }
            }
            let paths = scene.selected_paths();
            rows.push(Row::item("Open", Mark::Open, Action::Open(path.clone())));
            if paths.len() == 1 {
                rows.push(Row::item(
                    "Rename file or folder…",
                    Mark::Edit,
                    Action::RenameItem(path.clone()),
                ));
                if path.is_dir() {
                    rows.push(Row::item(
                        "Open folder in a new tab",
                        Mark::Stack,
                        Action::OpenFolderTab(path.clone()),
                    ));
                }
            }
            rows.push(Row::item(
                "Copy",
                Mark::Stack,
                Action::CopyItems(paths.clone()),
            ));
            if let Some(folder) = path.parent() {
                rows.push(Row::item(
                    "Open containing folder",
                    Mark::Open,
                    Action::Explorer(folder.to_owned()),
                ));
            }
            rows.push(Row::item(
                "Properties",
                Mark::Settings,
                Action::ItemProperties(path.clone()),
            ));
            rows.push(Row::item(
                "Windows file menu…",
                Mark::Open,
                Action::ShellMenu(paths.clone()),
            ));
            if scene.portal.is_some() && style.portal_recycle {
                rows.push(Row::item(
                    "Move to Recycle Bin",
                    Mark::Remove,
                    Action::RecycleItems(paths.clone()),
                ));
            }
            if !scene.folder {
                rows.push(Row::item(
                    if paths.len() > 1 {
                        "Remove selected references"
                    } else {
                        "Remove from fence"
                    },
                    Mark::Remove,
                    Action::RemoveItems(paths.clone()),
                ));
                if paths.len() == 1 && path.extension().is_some() {
                    rows.push(Row::item(
                        "Auto-file this type from its folder",
                        Mark::Sort,
                        Action::Rule(path.clone()),
                    ));
                }
                let active = self.active(&self.panels[index].id);
                let targets: Vec<_> = self
                    .layout
                    .zones
                    .iter()
                    .filter(|zone| {
                        zone.id != active && matches!(zone.content, ZoneContent::Group { .. })
                    })
                    .map(|zone| {
                        Row::item(
                            zone.title.clone(),
                            Mark::Icon(zone.style.icon),
                            Action::MoveReferences {
                                paths: paths.clone(),
                                target: zone.id.clone(),
                            },
                        )
                    })
                    .collect();
                if !targets.is_empty() {
                    rows.push(Row::group("Move reference to fence", Mark::Stack, targets));
                }
            }
            rows.push(Row::Separator);
        }
        if let Some(portal) = &scene.portal {
            rows.push(Row::choice(
                "Copy dropped files into this folder",
                Mark::Stack,
                style.portal_copy_drop,
                Action::PortalCopyDrop,
            ));
            if style.portal_copy_drop {
                rows.push(Row::choice(
                    "Allow Shift-drag to move files",
                    Mark::Stack,
                    style.portal_move_drop,
                    Action::PortalMoveDrop,
                ));
            }
            rows.push(Row::choice(
                "Enable Move to Recycle Bin",
                Mark::Remove,
                style.portal_recycle,
                Action::PortalRecycle,
            ));
            if portal.back {
                rows.push(Row::item(
                    "Go back",
                    Mark::Back,
                    Action::Navigate(Navigate::Back),
                ));
            }
            if portal.forward {
                rows.push(Row::item(
                    "Go forward",
                    Mark::Open,
                    Action::Navigate(Navigate::Forward),
                ));
            }
            if portal.up {
                rows.push(Row::item(
                    "Go up",
                    Mark::Open,
                    Action::Navigate(Navigate::Up),
                ));
            }
            rows.push(Row::item(
                "Open current folder in RustyFiles",
                Mark::Open,
                Action::Explorer(portal.path.clone()),
            ));
            rows.push(Row::Separator);
        }
        let panel = &self.panels[index];
        rows.push(Row::item(
            if panel.foldable_edge().is_some() {
                "Keep expanded"
            } else {
                "Roll up"
            },
            Mark::Draw,
            Action::Roll,
        ));
        rows.push(Row::choice(
            "Lock position and size",
            Mark::Draw,
            scene.locked,
            Action::Lock,
        ));
        rows.push(Row::choice(
            "Stay visible when fences are hidden",
            Mark::Icon(Icon::Grid),
            self.layout
                .zone(&panel.id)
                .is_some_and(|zone| zone.keep_visible),
            Action::KeepVisible,
        ));
        if !self.desktops.listed.is_empty() || self.desktops.current.is_some() {
            let current = self.layout.zone(&panel.id).and_then(|zone| zone.desktop);
            let mut rows_for_desktop = vec![Row::choice(
                "All desktops",
                Mark::Icon(Icon::Grid),
                current.is_none(),
                Action::Desktop(None),
            )];
            let mut choices = self.desktops.listed.clone();
            if let Some(id) = self.desktops.current
                && !choices.contains(&id)
            {
                choices.push(id);
            }
            rows_for_desktop.extend(choices.into_iter().enumerate().map(|(i, id)| {
                let label = if self.desktops.current == Some(id) {
                    format!("Desktop {} (current)", i + 1)
                } else {
                    format!("Desktop {}", i + 1)
                };
                Row::choice(
                    label,
                    Mark::Icon(Icon::Grid),
                    current == Some(id),
                    Action::Desktop(Some(id)),
                )
            }));
            rows.push(Row::group(
                "Virtual desktop",
                Mark::Icon(Icon::Grid),
                rows_for_desktop,
            ));
        }
        if !scene.locked {
            rows.push(Row::item("Fit to content", Mark::Draw, Action::Fit));
        }
        if matches!(scene.widget, Some(Widget::Note(_))) {
            rows.push(Row::item("Edit note…", Mark::Edit, Action::EditNote));
        }
        if matches!(scene.widget, Some(Widget::Script(_))) {
            let running = self.scripts.contains_key(&scene.tabs[scene.active].id);
            rows.push(Row::item(
                if running {
                    "Refresh script"
                } else {
                    "Run script"
                },
                Mark::Reset,
                Action::RunScript,
            ));
            if running {
                rows.push(Row::item("Stop script", Mark::Close, Action::StopScript));
            }
            rows.push(Row::item(
                "Script settings…",
                Mark::Edit,
                Action::EditScript,
            ));
        }
        if scene.widget.is_none() {
            rows.push(Row::item("Filter files…", Mark::Sort, Action::Filter));
        }
        rows.extend([
            Row::item("Rename…", Mark::Edit, Action::Rename),
            Row::group(
                "Icon",
                Mark::Icon(Icon::Grid),
                vec![
                    Row::item("Choose icon file…", Mark::Open, Action::CustomIcon),
                    Row::item(
                        "Use the folder or first item icon",
                        Mark::Reset,
                        Action::AutoIcon,
                    ),
                    Row::item("No icon", Mark::Reset, Action::NoIcon),
                ],
            ),
            Row::group(
                "Color",
                Mark::Color,
                system::COLOR_PRESETS
                    .into_iter()
                    .map(|(color, name)| {
                        Row::choice(
                            name,
                            Mark::Color,
                            style.color == Some(color),
                            Action::PresetColor(color),
                        )
                    })
                    .chain([
                        Row::Separator,
                        Row::item("Choose color…", Mark::Color, Action::Color),
                        Row::item("Use RustyFiles accent", Mark::Reset, Action::ResetColor),
                    ])
                    .collect(),
            ),
            Row::group(
                "View",
                Mark::Icon(Icon::Grid),
                vec![
                    Row::choice(
                        "Icon grid",
                        Mark::Icon(Icon::Grid),
                        style.item_view == ItemView::Grid,
                        Action::View(ItemView::Grid),
                    ),
                    Row::choice(
                        "List",
                        Mark::Sort,
                        style.item_view == ItemView::List,
                        Action::View(ItemView::List),
                    ),
                    Row::choice(
                        "Details",
                        Mark::Sort,
                        style.item_view == ItemView::Details,
                        Action::View(ItemView::Details),
                    ),
                    Row::item("Smaller icons", Mark::Draw, Action::SmallIcons),
                    Row::item("Larger icons", Mark::Draw, Action::LargeIcons),
                ],
            ),
            Row::group(
                "File names",
                Mark::Edit,
                vec![
                    Row::choice(
                        "Follow add-on setting",
                        Mark::Reset,
                        style.show_names.is_none(),
                        Action::Names(None),
                    ),
                    Row::choice(
                        "Show names",
                        Mark::Edit,
                        style.show_names == Some(true),
                        Action::Names(Some(true)),
                    ),
                    Row::choice(
                        "Hide names",
                        Mark::Close,
                        style.show_names == Some(false),
                        Action::Names(Some(false)),
                    ),
                ],
            ),
        ]);
        if scene.tabs.len() > 1 {
            rows.push(Row::item("Detach active tab", Mark::Open, Action::Detach));
        }
        let other: Vec<_> = self
            .panels
            .iter()
            .filter(|panel| panel.hwnd != hwnd)
            .filter_map(|panel| {
                self.layout.zone(self.active(&panel.id)).map(|zone| {
                    Row::item(
                        zone.title.clone(),
                        Mark::Icon(zone.style.icon),
                        Action::Merge(panel.id.clone()),
                    )
                })
            })
            .collect();
        if !other.is_empty() {
            rows.push(Row::group("Stack with", Mark::Stack, other));
        }
        if scene.widget.is_none()
            && (scene.portal.is_some() || !scene.folder && scene.paths.is_empty())
        {
            rows.push(Row::item(
                "Choose folder…",
                Mark::Icon(Icon::Folder),
                Action::Folder,
            ));
        }
        if scene.widget.is_none() {
            rows.push(Row::group("Sort by", Mark::Sort, Self::sort_rows(style)));
        }
        if !scene.folder {
            rows.push(Row::item(
                "Paste file references",
                Mark::Stack,
                Action::PasteReferences,
            ));
            rows.push(Row::item("Add sorting rule…", Mark::Sort, Action::NewRule));
            let active = self.active(&self.panels[index].id);
            if self.layout.rules.iter().any(|rule| rule.target == active) {
                rows.push(Row::item(
                    "Remove this fence’s sorting rules",
                    Mark::Remove,
                    Action::ClearRules,
                ));
            }
        }
        if self
            .layout
            .zone(&scene.tabs[scene.active].id)
            .is_some_and(|zone| matches!(zone.content, ZoneContent::Smart { .. }))
        {
            rows.push(Row::item(
                "Edit smart fence…",
                Mark::Edit,
                Action::EditSmart,
            ));
        }
        rows.extend([
            Row::Separator,
            Row::item("Create fence", Mark::Add, Action::Create),
            Row::item("Draw fence…", Mark::Draw, Action::Draw),
            Self::smart_menu(),
            Row::item("Fence options…", Mark::Settings, Action::FenceOptions),
            Row::item("Settings…", Mark::Settings, Action::Settings),
            Row::item("Remove fence", Mark::Remove, Action::Remove),
        ]);
        if let Some(action) = self.menu(self.panels[index].hwnd, point, rows) {
            if matches!(action, Action::Create) {
                self.command(Command::Create(point))?;
            } else {
                self.action(hwnd, action)?;
            }
        }
        Ok(())
    }

    pub(super) fn sort_rows(style: Style) -> Vec<Row<Action>> {
        let mut sorts: Vec<_> = [
            ("Default order", SortOrder::Manual),
            ("Name", SortOrder::Name),
            ("Type", SortOrder::Type),
            ("Size", SortOrder::Size),
            ("Date", SortOrder::Date),
        ]
        .into_iter()
        .map(|(label, sort)| Row::choice(label, Mark::Sort, style.sort == sort, Action::Sort(sort)))
        .collect();
        sorts.push(Row::choice(
            "Reverse order",
            Mark::Sort,
            style.reverse,
            Action::ReverseSort,
        ));
        sorts.push(Row::choice(
            "Group by date",
            Mark::Sort,
            style.group_by_date,
            Action::GroupDate,
        ));
        sorts.push(Row::choice(
            "Folders first",
            Mark::Icon(Icon::Folder),
            style.folders_first,
            Action::FoldersFirst,
        ));
        sorts
    }

    pub(super) fn smart_menu() -> Row<Action> {
        Row::group(
            "Create smart fence",
            Mark::Icon(Icon::Folder),
            [
                ("Recent files…", SmartPreset::Recent),
                ("Large files…", SmartPreset::Large),
                ("Images…", SmartPreset::Images),
                ("PDF documents…", SmartPreset::Pdf),
                ("Custom search…", SmartPreset::Custom),
            ]
            .into_iter()
            .map(|(name, preset)| Row::item(name, Mark::Sort, Action::Smart(preset)))
            .collect(),
        )
    }

    pub(super) fn menu<T>(&self, owner: HWND, point: POINT, rows: Vec<Row<T>>) -> Option<T> {
        interface::menu(
            owner,
            rows,
            &self.look,
            point,
            self.look.material(Material::Host) == Material::LiquidGlass,
        )
    }
}

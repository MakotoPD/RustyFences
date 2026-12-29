use super::*;
use interface::Field;
use organize::{DesktopGroup, EntryKind, MAX_RESULTS, SuggestedGroup, default_result_limit};
use windows::Win32::System::Ole::OleInitialize;
use windows::core::PCWSTR;

pub(super) struct PendingSuggestions {
    point: POINT,
    desktop_roots: Option<Vec<PathBuf>>,
    results: mpsc::Receiver<Result<Vec<Entry>, String>>,
}

fn field(label: &'static str, hint: &'static str, value: impl Into<String>) -> Field {
    Field {
        label,
        hint,
        value: value.into(),
    }
}

fn number(value: Option<impl ToString>) -> String {
    value.map_or_else(String::new, |value| value.to_string())
}

fn criteria(filter: &Filter) -> [Field; 8] {
    [
        field("Name contains", "Optional words", filter.name.clone()),
        field(
            "Extensions",
            "For example: pdf, docx",
            filter.extensions.join(", "),
        ),
        field(
            "Wildcard",
            "For example: invoice-*.pdf",
            filter.wildcard.clone(),
        ),
        field(
            "Minimum size in MB",
            "Optional",
            megabytes(filter.min_bytes),
        ),
        field(
            "Maximum size in MB",
            "Optional",
            megabytes(filter.max_bytes),
        ),
        field(
            "Created or modified in the last days",
            "Optional",
            number(filter.days),
        ),
        field(
            "Item type",
            "Any, File, Folder, or Shortcut",
            match filter.kind {
                EntryKind::Any => "Any",
                EntryKind::File => "File",
                EntryKind::Folder => "Folder",
                EntryKind::Shortcut => "Shortcut",
            },
        ),
        field(
            "Shortcut target contains",
            "Optional path or URL words",
            filter.shortcut_target.clone(),
        ),
    ]
}

fn megabytes(bytes: Option<u64>) -> String {
    bytes.map_or_else(String::new, |bytes| (bytes as f64 / 1_048_576.).to_string())
}

fn parse_mb(value: &str) -> Result<Option<u64>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    let value = value
        .trim()
        .parse::<f64>()
        .map_err(|_| "Enter a size in megabytes.")?;
    let bytes = value * 1_048_576.;
    if !bytes.is_finite() || !(0. ..=u64::MAX as f64).contains(&bytes) {
        return Err("File sizes must be nonnegative and fit in a 64-bit byte count.".into());
    }
    Ok(Some(bytes.round() as u64))
}

fn condition(values: [String; 8]) -> Result<Filter, String> {
    let [name, extensions, wildcard, min, max, days, kind, shortcut] = values;
    let kind = match kind.trim().to_ascii_lowercase().as_str() {
        "" | "any" => EntryKind::Any,
        "file" => EntryKind::File,
        "folder" => EntryKind::Folder,
        "shortcut" => EntryKind::Shortcut,
        _ => return Err("Choose Any, File, Folder, or Shortcut.".into()),
    };
    let filter = Filter {
        name: name.trim().into(),
        extensions: extensions
            .split([',', ';'])
            .map(str::trim)
            .map(|ext| ext.trim_start_matches('.'))
            .filter(|ext| !ext.is_empty())
            .map(str::to_owned)
            .collect(),
        wildcard: wildcard.trim().into(),
        min_bytes: parse_mb(&min)?,
        max_bytes: parse_mb(&max)?,
        days: if days.trim().is_empty() {
            None
        } else {
            Some(
                days.trim()
                    .parse()
                    .map_err(|_| "Enter a whole number of days.")?,
            )
        },
        kind,
        shortcut_target: shortcut.trim().into(),
    };
    if !filter.valid() {
        return Err(
            "The minimum size must be at most the maximum, and days must be positive.".into(),
        );
    }
    Ok(filter)
}

fn absolute_folder(value: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(value.trim());
    if path.is_absolute() {
        Ok(path)
    } else {
        Err("Enter the full path to a source folder.".into())
    }
}

impl App {
    pub(super) fn plan_organization(&mut self, root: PathBuf) {
        self.start_organization(vec![root], false);
    }

    pub(super) fn organize_desktop(&mut self) -> Result<(), String> {
        self.start_organization(system::desktop_roots()?, true);
        Ok(())
    }

    fn start_organization(&mut self, roots: Vec<PathBuf>, desktop: bool) {
        if self.desktop_suggestions.is_some() {
            return;
        }
        let (sender, results) = mpsc::channel();
        let desktop_roots = desktop.then(|| roots.clone());
        std::thread::spawn(move || {
            // SAFETY: This worker owns the STA and balances initialization with its local guard.
            let ole = unsafe { OleInitialize(None) }.ok().map(|()| Ole);
            let entries = roots.into_iter().try_fold(Vec::new(), |mut entries, root| {
                let source = Source::Folder(root.clone());
                let files = if ole.is_some() && desktop {
                    organize::scan_with_shortcuts(&source, system::desktop_shortcut_target)
                } else if ole.is_some() {
                    organize::scan_with_shortcuts(&source, system::shortcut_target)
                } else {
                    organize::scan(&source)
                }
                .map_err(|error| format!("Could not read {}. {error}", root.display()))?;
                entries.extend(files);
                Ok(entries)
            });
            let _ = sender.send(entries);
        });
        self.desktop_suggestions = Some(PendingSuggestions {
            point: cursor(),
            desktop_roots,
            results,
        });
    }

    pub(super) fn finish_organization(&mut self) -> Result<(), String> {
        let Some(pending) = &self.desktop_suggestions else {
            return Ok(());
        };
        let entries = match pending.results.try_recv() {
            Ok(entries) => entries,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The file organizer stopped while scanning.".into())
            }
        };
        let pending = self.desktop_suggestions.take().expect("pending organizer");
        let entries = entries?;
        if let Some(roots) = pending.desktop_roots {
            return self.apply_desktop_organization(&roots, entries, pending.point);
        }
        let suggestions = self.group_suggestions(entries);
        let locale = self.look.locale();
        if suggestions.is_empty() {
            self.no_ungrouped_files();
            return Ok(());
        }
        let count = suggestions
            .iter()
            .map(|group| group.items.len())
            .sum::<usize>();
        let mut rows = vec![Row::item(
            format!("{} · {count}", locale.text("Create all fences")),
            Mark::Add,
            None,
        )];
        rows.extend(suggestions.iter().enumerate().map(|(index, group)| {
            Row::item(
                format!(
                    "{} {} · {}",
                    locale.text("Create"),
                    locale.text(group.category.title()),
                    group.items.len()
                ),
                Mark::Add,
                Some(index),
            )
        }));
        let Some(selection) = self.menu(self.control, pending.point, rows) else {
            return Ok(());
        };
        let chosen = suggestions
            .into_iter()
            .enumerate()
            .filter_map(|(index, group)| {
                selection
                    .is_none_or(|selected| selected == index)
                    .then_some(group)
            })
            .collect();
        self.apply_suggestions(chosen, pending.point, false)
    }

    fn no_ungrouped_files(&self) {
        let message = system::wide(self.look.locale().text("No ungrouped files were found."));
        // SAFETY: The controller belongs to this thread and the terminated
        // message stays alive while Windows displays it.
        unsafe {
            let _ = MessageBoxW(
                Some(self.control),
                PCWSTR(message.as_ptr()),
                w!("RustyFences"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    pub(super) fn group_suggestions(&self, entries: Vec<Entry>) -> Vec<SuggestedGroup> {
        let key = |path: &Path| path.to_string_lossy().to_lowercase();
        let mut known: HashSet<_> = self
            .layout
            .zones
            .iter()
            .filter_map(|zone| match &zone.content {
                ZoneContent::Group { items } => Some(items.as_slice()),
                _ => None,
            })
            .flatten()
            .chain(self.assignments.values().flatten())
            .map(|path| key(path))
            .collect();
        organize::suggested_groups(entries.into_iter().filter(|entry| {
            entry.path.is_absolute()
                && (!entry.hidden || self.interaction.show_hidden_files)
                && known.insert(key(&entry.path))
        }))
    }

    fn apply_desktop_organization(
        &mut self,
        roots: &[PathBuf],
        entries: Vec<Entry>,
        point: POINT,
    ) -> Result<(), String> {
        let roots: HashSet<_> = roots.iter().map(|root| paths::comparison(root)).collect();
        let on_desktop = |path: &Path| {
            path.parent()
                .is_some_and(|parent| roots.contains(&paths::comparison(parent)))
        };
        let locale = self.look.locale();
        let managed: HashMap<_, _> = self
            .layout
            .zones
            .iter()
            .filter_map(|zone| {
                let ZoneContent::Group { items } = &zone.content else {
                    return None;
                };
                // Legacy automatic fences have no marker. Recognize their default titles
                // only in unchanged group styling and when all their references are desktop files.
                let category = zone.desktop_group.or_else(|| {
                    (zone.style == Style::default()
                        && zone.title_icon.is_none()
                        && zone.font.is_none()
                        && !items.is_empty()
                        && items.iter().all(|path| on_desktop(path)))
                    .then(|| {
                        DesktopGroup::ALL.into_iter().find(|category| {
                            zone.title == category.title()
                                || zone.title == locale.text(category.title())
                        })
                    })
                    .flatten()
                })?;
                Some((zone.id.clone(), category))
            })
            .collect();
        let mut known: HashSet<_> = self
            .layout
            .zones
            .iter()
            .filter_map(|zone| match &zone.content {
                ZoneContent::Group { items } if !managed.contains_key(&zone.id) => {
                    Some(items.as_slice())
                }
                _ => None,
            })
            .flatten()
            .chain(self.assignments.values().flatten())
            .map(|path| paths::comparison(path))
            .collect();
        let mut groups = organize::suggested_groups(entries.into_iter().filter(|entry| {
            paths::usable(&entry.path)
                && (self.interaction.show_hidden_files || !self.entry_is_hidden(true, entry))
                && known.insert(paths::comparison(&entry.path))
        }));
        let mut destinations: HashMap<_, _> = groups
            .iter()
            .flat_map(|group| {
                group
                    .items
                    .iter()
                    .map(|path| (paths::comparison(path), group.category))
            })
            .collect();
        let mut changed = false;
        for zone in &mut self.layout.zones {
            if let Some(&category) = managed.get(&zone.id)
                && let ZoneContent::Group { items } = &mut zone.content
            {
                let before = items.len();
                items.retain(|path| {
                    let key = paths::comparison(path);
                    match destinations.get(&key) {
                        Some(&target) if target == category => {
                            destinations.remove(&key);
                            true
                        }
                        Some(_) => false,
                        None => true,
                    }
                });
                changed |= before != items.len();
                zone.desktop_group = Some(category);
            }
        }
        for group in &mut groups {
            group
                .items
                .retain(|path| destinations.contains_key(&paths::comparison(path)));
            if !group.items.is_empty()
                && let Some(zone) = self.layout.zones.iter_mut().find(|zone| {
                    zone.desktop_group == Some(group.category)
                        && matches!(zone.content, ZoneContent::Group { .. })
                })
                && let ZoneContent::Group { items } = &mut zone.content
            {
                items.append(&mut group.items);
                changed = true;
            }
        }
        groups.retain(|group| !group.items.is_empty());
        if groups.is_empty() && !changed {
            self.no_ungrouped_files();
            return Ok(());
        }
        self.apply_suggestions(groups, point, true)
    }

    fn apply_suggestions(
        &mut self,
        groups: Vec<SuggestedGroup>,
        point: POINT,
        desktop: bool,
    ) -> Result<(), String> {
        let area = system::work_at(point);
        let spacing = self.layout.appearance().snapping.gap.min(32);
        let areas = std::iter::once(area)
            .chain(
                system::work_areas()
                    .into_iter()
                    .filter(|other| desktop && *other != area),
            )
            .map(|area| {
                let dpi = system::dpi_at(POINT {
                    x: area.x,
                    y: area.y,
                });
                let gap = px(spacing, dpi);
                let desired = Bounds {
                    x: area.x.saturating_add_unsigned(gap),
                    y: area.y.saturating_add_unsigned(gap),
                    width: px(340, dpi).min(area.width),
                    height: px(220, dpi).min(area.height),
                };
                (area, desired, gap)
            })
            .collect::<Vec<_>>();
        let mut occupied: Vec<_> = self
            .panels
            .iter()
            .filter(|panel| self.on_desktop(&panel.id))
            .map(|panel| panel.shown)
            .collect();
        let mut previous = None::<(String, Bounds)>;
        for group in groups {
            let slot = areas
                .iter()
                .find_map(|&(area, desired, gap)| {
                    rustyfences::placement::nearest_open(desired, area, &occupied, gap)
                })
                .or_else(|| {
                    if previous.is_none() && desktop {
                        let (_, desired, _) = areas[0];
                        Some(Bounds {
                            x: point
                                .x
                                .clamp(area.x, area.right().saturating_sub_unsigned(desired.width)),
                            y: point.y.clamp(
                                area.y,
                                area.bottom().saturating_sub_unsigned(desired.height),
                            ),
                            ..desired
                        })
                    } else {
                        None
                    }
                });
            let bounds = slot
                .or_else(|| previous.as_ref().map(|(_, bounds)| *bounds))
                .ok_or("Make space on this display to add an organized fence.")?;
            let id = self.next_fence_id();
            self.append_zone(
                id.clone(),
                self.look.locale().text(group.category.title()).into(),
                bounds,
                None,
                ZoneContent::Group { items: group.items },
            );
            if desktop && let Some(zone) = self.layout.zone_mut(&id) {
                zone.desktop_group = Some(group.category);
            }
            if slot.is_some() {
                occupied.push(bounds);
                previous = Some((id, bounds));
            } else if let Some((owner, _)) = &previous {
                self.layout.merge(&id, owner);
            }
        }
        if self.hidden {
            self.set_hidden(false);
        }
        self.update_assignments();
        self.reconcile()?;
        self.save()
    }

    pub(super) fn smart_editor(
        &self,
        title: &str,
        search: &SmartSearch,
    ) -> Result<Option<(String, SmartSearch)>, String> {
        let fields = [
            field("Fence name", "Smart fence", title),
            field(
                "Source folder",
                "Full folder path",
                search.root.to_string_lossy(),
            ),
            field(
                "Include subfolders",
                "Yes or No",
                if search.recursive { "Yes" } else { "No" },
            ),
            field("Maximum results", "1 to 1000", search.limit.to_string()),
        ]
        .into_iter()
        .chain(criteria(&search.filter))
        .collect();
        let Some(values) = interface::fields(&self.look, "Smart fence", fields) else {
            return Ok(None);
        };
        let [title, root, recursive, limit, rest @ ..]: [String; 12] = values
            .try_into()
            .map_err(|_| "The search editor returned unexpected fields.")?;
        let title = title.trim();
        if title.is_empty() || title.encode_utf16().count() > 255 {
            return Err("Enter a fence name up to 255 characters.".into());
        }
        let recursive = match recursive.trim().to_ascii_lowercase().as_str() {
            "yes" => true,
            "no" => false,
            _ => return Err("Enter Yes or No for Include subfolders.".into()),
        };
        let limit = limit
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|limit| (1..=MAX_RESULTS).contains(limit))
            .ok_or("Enter a maximum result count between 1 and 1000.")?;
        Ok(Some((
            title.into(),
            SmartSearch {
                root: absolute_folder(&root)?,
                recursive,
                limit,
                filter: condition(rest)?,
            },
        )))
    }

    pub(super) fn edit_smart(&mut self, _hwnd: HWND, id: &str) -> Result<(), String> {
        let Some(Zone {
            title,
            content: ZoneContent::Smart { search },
            ..
        }) = self.layout.zone(id)
        else {
            return Ok(());
        };
        if let Some((title, search)) = self.smart_editor(title, search)?
            && let Some(zone) = self.layout.zone_mut(id)
        {
            zone.title = title;
            zone.content = ZoneContent::Smart { search };
            self.scroll.remove(id);
            self.reconcile()?;
            self.save()?;
        }
        Ok(())
    }

    pub(super) fn rule_editor(&self, rule: &Rule) -> Result<Option<Rule>, String> {
        let fields = [
            field(
                "Source folder",
                "Full folder path",
                rule.source.to_string_lossy(),
            ),
            field(
                "Destination fence",
                "Group name or ID",
                self.layout
                    .zone(&rule.target)
                    .map_or_else(|| rule.target.clone(), |zone| zone.title.clone()),
            ),
        ]
        .into_iter()
        .chain(criteria(&rule.filter))
        .collect();
        let Some(values) = interface::fields(&self.look, "Sorting rule", fields) else {
            return Ok(None);
        };
        let [source, target, rest @ ..]: [String; 10] = values
            .try_into()
            .map_err(|_| "The rule editor returned unexpected fields.")?;
        let target = target.trim();
        let groups = || {
            self.layout
                .zones
                .iter()
                .filter(|zone| matches!(zone.content, ZoneContent::Group { .. }))
        };
        let destination = if let Some(id) = groups().find(|zone| zone.id == target) {
            id
        } else {
            let mut matching = groups().filter(|zone| zone.title.eq_ignore_ascii_case(target));
            let zone = matching
                .next()
                .ok_or("Choose the name or ID of a group fence.")?;
            if matching.next().is_some() {
                if self
                    .layout
                    .zone(&rule.target)
                    .is_some_and(|group| group.title == target)
                {
                    self.layout.zone(&rule.target).expect("matched group")
                } else {
                    return Err("More than one group has this name. Enter the fence ID.".into());
                }
            } else {
                zone
            }
        };
        let filter = condition(rest)?;
        if filter == Filter::default() {
            return Err("Set at least one sorting condition.".into());
        }
        Ok(Some(Rule {
            source: absolute_folder(&source)?,
            target: destination.id.clone(),
            filter,
        }))
    }

    pub(super) fn manage_rules(&mut self, hwnd: HWND) -> Result<(), String> {
        enum Change {
            Edit,
            Earlier,
            Later,
            Remove,
        }
        let mut rows = vec![Row::item("Create sorting rule…", Mark::Add, None)];
        for (index, rule) in self.layout.rules.iter().enumerate() {
            let group = self
                .layout
                .zone(&rule.target)
                .map_or(rule.target.as_str(), |zone| zone.title.as_str());
            let source = rule
                .source
                .file_name()
                .unwrap_or(rule.source.as_os_str())
                .to_string_lossy();
            let label = format!("{} · {source} → {group}", index + 1);
            let mut actions = vec![Row::item("Edit…", Mark::Edit, Some((index, Change::Edit)))];
            if index != 0 {
                actions.push(Row::item(
                    "Raise priority",
                    Mark::Sort,
                    Some((index, Change::Earlier)),
                ));
            }
            if index + 1 < self.layout.rules.len() {
                actions.push(Row::item(
                    "Lower priority",
                    Mark::Sort,
                    Some((index, Change::Later)),
                ));
            }
            actions.push(Row::item(
                "Remove rule",
                Mark::Remove,
                Some((index, Change::Remove)),
            ));
            rows.push(Row::group(label, Mark::Sort, actions));
        }
        match self.menu(hwnd, cursor(), rows) {
            None => return Ok(()),
            Some(None) => {
                let Some(group) = self
                    .layout
                    .zones
                    .iter()
                    .find(|zone| matches!(zone.content, ZoneContent::Group { .. }))
                else {
                    return Err("Create a group fence before adding a sorting rule.".into());
                };
                let id = group.id.clone();
                return self.add_rule(hwnd, &id, None);
            }
            Some(Some((i, Change::Edit))) => {
                let Some(rule) = self.rule_editor(&self.layout.rules[i])? else {
                    return Ok(());
                };
                self.layout.rules[i] = rule;
            }
            Some(Some((i, Change::Earlier))) => self.layout.rules.swap(i, i - 1),
            Some(Some((i, Change::Later))) => self.layout.rules.swap(i, i + 1),
            Some(Some((i, Change::Remove))) => {
                self.layout.rules.remove(i);
            }
        }
        self.update_assignments();
        self.reconcile()?;
        self.save()
    }

    pub(super) fn default_smart_search(root: PathBuf, filter: Filter) -> SmartSearch {
        SmartSearch {
            root,
            recursive: true,
            filter,
            limit: default_result_limit(),
        }
    }
}

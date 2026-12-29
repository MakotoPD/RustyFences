use super::*;
use interface::Field;
use organize::{EntryKind, MAX_RESULTS, SuggestedGroup, default_result_limit};
use windows::Win32::System::Ole::OleInitialize;
use windows::core::PCWSTR;

pub(super) struct PendingSuggestions {
    point: POINT,
    automatic: bool,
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
        self.start_organization(root, false);
    }

    pub(super) fn start_organization(&mut self, root: PathBuf, automatic: bool) {
        if self.desktop_suggestions.is_some() {
            return;
        }
        let (sender, results) = mpsc::channel();
        std::thread::spawn(move || {
            let source = Source::Folder(root.clone());
            // SAFETY: This worker owns the STA and balances initialization with its local guard.
            let ole = unsafe { OleInitialize(None) }.ok().map(|()| Ole);
            let entries = if ole.is_some() {
                organize::scan_with_shortcuts(&source, system::shortcut_target)
            } else {
                organize::scan(&source)
            }
            .map_err(|error| format!("Could not read {}. {error}", root.display()));
            let _ = sender.send(entries);
        });
        self.desktop_suggestions = Some(PendingSuggestions {
            point: cursor(),
            automatic,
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
        let suggestions = self.group_suggestions(entries?);
        let locale = self.look.locale();
        if suggestions.is_empty() {
            let message = system::wide(locale.text("No ungrouped files were found."));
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
            return Ok(());
        }
        if pending.automatic {
            return self.apply_suggestions(suggestions, pending.point);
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
                    locale.text(group.title),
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
        self.apply_suggestions(chosen, pending.point)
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

    pub(super) fn apply_suggestions(
        &mut self,
        groups: Vec<SuggestedGroup>,
        point: POINT,
    ) -> Result<(), String> {
        let area = system::work_at(point);
        let dpi = system::dpi_at(point);
        let gap = px(self.layout.appearance().snapping.gap.min(32), dpi);
        let mut occupied: Vec<_> = self
            .panels
            .iter()
            .filter(|panel| self.on_desktop(&panel.id) && panel.shown.overlaps(area, 0))
            .map(|panel| panel.shown)
            .collect();
        let desired = Bounds {
            x: area.x.saturating_add_unsigned(gap),
            y: area.y.saturating_add_unsigned(gap),
            width: px(340, dpi),
            height: px(220, dpi),
        };
        let mut previous = None::<(String, Bounds)>;
        for group in groups {
            let slot = rustyfences::placement::nearest_open(desired, area, &occupied, gap);
            let bounds = slot
                .or_else(|| previous.as_ref().map(|(_, bounds)| *bounds))
                .ok_or("Make space on this display to add an organized fence.")?;
            let id = self.next_fence_id();
            self.append_zone(
                id.clone(),
                self.look.locale().text(group.title).into(),
                bounds,
                None,
                ZoneContent::Group { items: group.items },
            );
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

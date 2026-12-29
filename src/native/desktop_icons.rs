use super::{App, system};
use rustyfences::layout::ZoneContent;
use serde::Serialize;
use std::path::PathBuf;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::UI::WindowsAndMessaging::{RemovePropW, SetPropW};
use windows::core::{PCWSTR, w};

const MARK: PCWSTR = w!("rustyfiles.RustyFencesDesktopIcons");

#[derive(Serialize)]
struct Publication<'a> {
    version: u8,
    controller: usize,
    paths: &'a [PathBuf],
}

pub(super) struct DesktopIcons {
    path: Option<PathBuf>,
    controller: HWND,
    published: Vec<PathBuf>,
    advertised: bool,
}

impl DesktopIcons {
    pub fn new(path: Option<PathBuf>, controller: HWND) -> Self {
        Self {
            path,
            controller,
            published: Vec::new(),
            advertised: false,
        }
    }

    fn update(&mut self, mut paths: Vec<PathBuf>) {
        if paths.is_empty() {
            self.clear();
            return;
        }
        let Some(file) = &self.path else {
            return;
        };
        paths.sort_unstable();
        paths.dedup();
        if self.advertised && paths == self.published && file.is_file() {
            return;
        }
        let snapshot = Publication {
            version: 1,
            controller: self.controller.0 as usize,
            paths: &paths,
        };
        if let Err(error) = system::save_json(file, &snapshot) {
            eprintln!("RustyFences: desktop icon publication: {error}");
            self.clear();
            return;
        }
        // SAFETY: The live controller belongs to this UI thread. The window property is a
        // liveness check for RustyFiles. Windows deletes it with the controller.
        if unsafe { SetPropW(self.controller, MARK, Some(HANDLE(self.controller.0))) }.is_ok() {
            self.advertised = true;
            self.published = paths;
        } else {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        if std::mem::take(&mut self.advertised) {
            // SAFETY: The property belongs to the add-on's own live controller.
            unsafe {
                let _ = RemovePropW(self.controller, MARK);
            }
            self.published.clear();
        }
    }
}

impl App {
    pub(super) fn refresh_desktop_icons(&mut self) {
        let use_attributes = self.interaction.hide_grouped_desktop_files;
        let desktop_files = if use_attributes {
            self.layout
                .zones
                .iter()
                .filter_map(|zone| {
                    let ZoneContent::Group { items } = &zone.content else {
                        return None;
                    };
                    let owner = self
                        .layout
                        .stack(&zone.id)
                        .map_or(zone.id.as_str(), |stack| stack.owner());
                    self.is_visible(owner).then_some(items)
                })
                .flatten()
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if let Err(error) = self.desktop_files.update(use_attributes, desktop_files) {
            eprintln!("RustyFences desktop file visibility: {error}");
        }
        if !self.interaction.hide_grouped_desktop_icons {
            self.desktop_icons.clear();
            return;
        }
        let paths = self
            .layout
            .zones
            .iter()
            .filter(|zone| {
                let owner = self
                    .layout
                    .stack(&zone.id)
                    .map_or(zone.id.as_str(), |stack| stack.owner());
                self.is_visible(owner)
            })
            .filter(|zone| matches!(zone.content, ZoneContent::Group { .. }))
            .filter_map(|zone| {
                self.source(zone)
                    .and_then(|source| self.folders.get(&source))
            })
            .flat_map(|folder| &folder.entries)
            .filter(|entry| {
                entry.path.is_absolute()
                    && (self.interaction.show_hidden_files || !self.entry_is_hidden(true, entry))
            })
            .map(|entry| entry.path.clone())
            .collect();
        self.desktop_icons.update(paths);
    }
}

//! Explorer-style press, range and keyboard selection. The press/release rules follow
//! PecoFence (Apache-2.0), crates/app/src/fence_window/selection.rs.

use rustyfences::layout::Bounds;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Default)]
pub(super) struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Release {
    Keep,
    SelectOnly,
    Deselect,
}

#[derive(Default)]
pub(super) struct Selection {
    pub files: HashSet<PathBuf>,
    pub focus: Option<PathBuf>,
    pub active: bool,
    pub keyboard: bool,
    pub marquee: Option<Bounds>,
    pub revision: u64,
    anchor: Option<PathBuf>,
}

impl Selection {
    pub fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        self.files.clear();
        self.focus = None;
        self.anchor = None;
        self.keyboard = false;
        self.changed();
    }

    pub fn only(&mut self, path: &Path) {
        self.files.clear();
        self.files.insert(path.to_owned());
        self.focus = Some(path.to_owned());
        self.anchor = self.focus.clone();
        self.changed();
    }

    pub fn press(&mut self, items: &[PathBuf], i: usize, modifiers: Modifiers) -> Release {
        let path = &items[i];
        self.keyboard = false;
        self.focus = Some(path.clone());
        let selected = self.files.contains(path);
        if modifiers.shift {
            self.range(items, i, modifiers.ctrl);
        } else if modifiers.ctrl {
            self.files.insert(path.clone());
            self.anchor = Some(path.clone());
            self.changed();
            if selected {
                return Release::Deselect;
            }
        } else if selected {
            self.changed();
            if self.files.len() > 1 {
                return Release::SelectOnly;
            }
        } else {
            self.only(path);
        }
        Release::Keep
    }

    pub fn release(&mut self, path: &Path, action: Release) {
        match action {
            Release::Keep => {}
            Release::SelectOnly => self.only(path),
            Release::Deselect => {
                self.files.remove(path);
                self.changed();
            }
        }
    }

    pub fn cursor(&mut self, items: &[PathBuf], i: usize, modifiers: Modifiers) {
        self.keyboard = true;
        if modifiers.shift {
            self.range(items, i, false);
        } else if !modifiers.ctrl {
            self.only(&items[i]);
        }
        self.focus = Some(items[i].clone());
        self.changed();
    }

    fn range(&mut self, items: &[PathBuf], i: usize, add: bool) {
        let first = self
            .anchor
            .as_ref()
            .and_then(|path| items.iter().position(|item| item == path))
            .unwrap_or(i);
        self.anchor = Some(items[first].clone());
        if !add {
            self.files.clear();
        }
        self.files
            .extend(items[first.min(i)..=first.max(i)].iter().cloned());
        self.changed();
    }

    pub fn marquee(
        &mut self,
        bounds: Bounds,
        base: &HashSet<PathBuf>,
        items: impl Iterator<Item = PathBuf>,
        modifiers: Modifiers,
    ) {
        self.files.clone_from(base);
        for item in items {
            if !modifiers.ctrl || !self.files.remove(&item) {
                self.files.insert(item);
            }
        }
        self.marquee = Some(bounds);
        self.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_release_collapses_multiple_selection_but_press_keeps_it_for_dragging() {
        let items: Vec<_> = ["one", "two", "three"].map(PathBuf::from).into();
        let mut selection = Selection::default();
        selection.press(&items, 0, Modifiers::default());
        selection.press(
            &items,
            2,
            Modifiers {
                ctrl: false,
                shift: true,
            },
        );
        assert_eq!(selection.files.len(), 3);
        let action = selection.press(&items, 1, Modifiers::default());
        assert_eq!(selection.files.len(), 3);
        selection.release(&items[1], action);
        assert_eq!(selection.files, HashSet::from([items[1].clone()]));
        let action = selection.press(
            &items,
            1,
            Modifiers {
                ctrl: true,
                shift: false,
            },
        );
        assert!(selection.files.contains(&items[1]));
        selection.release(&items[1], action);
        assert!(selection.files.is_empty());
    }
}

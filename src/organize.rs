//! Search and routing for file references. The predicates and first-match
//! routing follow PecoFence (Apache-2.0), crates/core/src/rules.rs and smart.rs.

use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Filter {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub wildcard: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days: Option<u32>,
    #[serde(skip_serializing_if = "EntryKind::is_any")]
    pub kind: EntryKind,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub shortcut_target: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    #[default]
    Any,
    File,
    Folder,
    Shortcut,
}

impl EntryKind {
    fn is_any(&self) -> bool {
        *self == Self::Any
    }
}

impl Filter {
    pub fn matches(&self, item: &Entry, now: SystemTime) -> bool {
        let name = item.path.file_name().unwrap_or_default().to_string_lossy();
        let kind_matches = match self.kind {
            EntryKind::Any => true,
            EntryKind::File => !item.folder,
            EntryKind::Folder => item.folder,
            EntryKind::Shortcut => !item.folder && is_shortcut(&item.path),
        };
        kind_matches
            && name_matches(&name, &self.name)
            && (self.extensions.is_empty()
                || (!item.folder
                    && self.extensions.iter().any(|extension| {
                        name.to_lowercase().ends_with(&format!(
                            ".{}",
                            extension.trim_start_matches('.').to_lowercase()
                        ))
                    })))
            && (self.wildcard.is_empty() || glob_match(&self.wildcard, &name))
            && self
                .min_bytes
                .is_none_or(|size| !item.folder && item.bytes >= size)
            && self
                .max_bytes
                .is_none_or(|size| !item.folder && item.bytes <= size)
            && (self.shortcut_target.is_empty()
                || item
                    .shortcut
                    .as_ref()
                    .is_some_and(|target| name_matches(target, &self.shortcut_target)))
            && self.days.is_none_or(|days| {
                item.newest.is_some_and(|date| {
                    now.duration_since(date).unwrap_or_default()
                        <= Duration::from_secs(u64::from(days) * 86400)
                })
            })
    }

    pub fn valid(&self) -> bool {
        self.days != Some(0)
            && self
                .min_bytes
                .zip(self.max_bytes)
                .is_none_or(|(min, max)| min <= max)
            && self
                .extensions
                .iter()
                .all(|ext| !ext.trim_matches('.').trim().is_empty())
    }
}

pub fn name_matches(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query
        .split_whitespace()
        .all(|term| name.contains(&term.to_lowercase()))
}

// PecoFence's case-insensitive * and ? matching, using a remembered star to
// avoid recursive backtracking for names matched repeatedly in a folder scan.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<_> = pattern.to_lowercase().chars().collect();
    let t: Vec<_> = text.to_lowercase().chars().collect();
    let (mut i, mut j) = (0, 0);
    let mut star = None;
    while j < t.len() {
        match p.get(i) {
            Some('*') => {
                i += 1;
                star = Some((i, j));
            }
            Some(ch) if *ch == '?' || *ch == t[j] => {
                i += 1;
                j += 1;
            }
            _ => {
                let Some((after, at)) = star.as_mut() else {
                    return false;
                };
                *at += 1;
                (i, j) = (*after, *at);
            }
        }
    }
    p[i..].iter().all(|ch| *ch == '*')
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmartSearch {
    pub root: PathBuf,
    #[serde(default)]
    pub recursive: bool,
    #[serde(default)]
    pub filter: Filter,
    #[serde(default = "default_result_limit")]
    pub limit: usize,
}

pub const fn default_result_limit() -> usize {
    200
}
pub const MAX_RESULTS: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub source: PathBuf,
    pub target: String,
    pub filter: Filter,
}

pub fn route<'a>(
    rules: &'a [Rule],
    source: &Path,
    item: &Entry,
    now: SystemTime,
) -> Option<&'a str> {
    rules
        .iter()
        .find(|rule| rule.source == source && rule.filter.matches(item, now))
        .map(|rule| rule.target.as_str())
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Folder(PathBuf),
    Smart(SmartSearch, bool),
    Files(Vec<PathBuf>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub folder: bool,
    pub bytes: u64,
    pub newest: Option<SystemTime>,
    pub shortcut: Option<String>,
    pub hidden: bool,
}

pub fn scan(source: &Source) -> std::io::Result<Vec<Entry>> {
    scan_with_shortcuts(source, |_| None)
}

pub fn scan_with_shortcuts(
    source: &Source,
    mut shortcut_target: impl FnMut(&Path) -> Option<String>,
) -> std::io::Result<Vec<Entry>> {
    let (root, search, show_hidden) = match source {
        Source::Folder(path) => (path, None, true),
        Source::Smart(search, show_hidden) => (&search.root, Some(search), *show_hidden),
        Source::Files(paths) => {
            return Ok(paths
                .iter()
                .map(|path| {
                    let metadata = std::fs::symlink_metadata(path).ok();
                    Entry {
                        path: path.clone(),
                        folder: metadata.as_ref().is_some_and(is_directory),
                        bytes: metadata.as_ref().map_or(0, std::fs::Metadata::len),
                        newest: metadata.as_ref().and_then(|meta| meta.modified().ok()),
                        shortcut: None,
                        hidden: metadata.as_ref().is_some_and(is_hidden),
                    }
                })
                .collect());
        }
    };
    let mut dir = Some(std::fs::read_dir(root)?);
    let mut dirs = VecDeque::new();
    let now = SystemTime::now();
    let mut entries = Vec::new();
    let mut visited = 0;
    'scan: while let Some(current) = dir.take() {
        for item in current.filter_map(Result::ok) {
            visited += 1;
            if search.is_some() && visited > 20_000 {
                break 'scan;
            }
            let Ok(file_type) = item.file_type() else {
                continue;
            };
            let path = item.path();
            let meta = item.metadata().ok();
            let hidden = meta.as_ref().is_some_and(is_hidden);
            if hidden && !show_hidden {
                continue;
            }
            if file_type.is_dir()
                && search.is_some_and(|search| search.recursive)
                && meta.as_ref().is_some_and(|meta| !is_reparse(meta))
            {
                dirs.push_back(path.clone());
            }
            let shortcut = if !file_type.is_dir() && is_shortcut(&path) {
                shortcut_target(&path)
            } else {
                None
            };
            let entry = Entry {
                path,
                folder: file_type.is_dir() || meta.as_ref().is_some_and(is_directory),
                bytes: meta.as_ref().map_or(0, std::fs::Metadata::len),
                newest: meta
                    .as_ref()
                    .and_then(|meta| meta.created().ok().max(meta.modified().ok())),
                shortcut,
                hidden,
            };
            if search.is_none_or(|search| {
                (!entry.folder || search.filter.kind == EntryKind::Folder)
                    && search.filter.matches(&entry, now)
            }) {
                entries.push(entry);
            }
        }
        dir = std::iter::from_fn(|| dirs.pop_front()).find_map(|path| std::fs::read_dir(path).ok());
    }
    if let Some(search) = search {
        entries.sort_by(|a, b| b.newest.cmp(&a.newest).then_with(|| a.path.cmp(&b.path)));
        entries.truncate(search.limit.clamp(1, MAX_RESULTS));
    } else {
        entries.sort_by_cached_key(|entry| {
            entry
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        });
    }
    Ok(entries)
}

fn is_shortcut(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("lnk") || extension.eq_ignore_ascii_case("url")
        })
}

fn is_reparse(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn is_hidden(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 0x2;
        meta.file_attributes() & HIDDEN != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn is_directory(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const DIRECTORY: u32 = 0x10;
        meta.file_attributes() & DIRECTORY != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_dir()
    }
}

#[derive(Debug)]
pub struct FolderHistory {
    root: PathBuf,
    visits: Vec<PathBuf>,
    current: usize,
}

impl FolderHistory {
    pub fn new(root: PathBuf) -> Self {
        Self {
            visits: vec![root.clone()],
            root,
            current: 0,
        }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn path(&self) -> &Path {
        &self.visits[self.current]
    }
    pub fn can_back(&self) -> bool {
        self.current > 0
    }
    pub fn can_forward(&self) -> bool {
        self.current + 1 < self.visits.len()
    }
    pub fn open(&mut self, path: PathBuf) {
        if path != self.path() && path.starts_with(&self.root) {
            self.visits.truncate(self.current + 1);
            self.visits.push(path);
            self.current += 1;
        }
    }
    pub fn back(&mut self) {
        self.current = self.current.saturating_sub(1);
    }
    pub fn forward(&mut self) {
        self.current = (self.current + 1).min(self.visits.len() - 1);
    }
    pub fn up(&mut self) {
        if let Some(parent) = self.path().parent().filter(|_| self.path() != self.root) {
            self.open(parent.to_owned());
        }
    }
}

pub fn references<'a>(paths: impl Iterator<Item = &'a PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths.filter(|path| seen.insert(*path)).cloned().collect()
}

pub struct SuggestedGroup {
    pub category: DesktopGroup,
    pub items: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopGroup {
    Games,
    Programs,
    Documents,
    Photos,
    Projects,
    Folders,
    Other,
}

impl DesktopGroup {
    pub const ALL: [Self; 7] = [
        Self::Games,
        Self::Programs,
        Self::Documents,
        Self::Photos,
        Self::Projects,
        Self::Folders,
        Self::Other,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Games => "Games",
            Self::Programs => "Programs",
            Self::Documents => "Documents",
            Self::Photos => "Photos",
            Self::Projects => "Projects",
            Self::Folders => "Folders",
            Self::Other => "Other",
        }
    }
}

pub fn suggested_groups(entries: impl IntoIterator<Item = Entry>) -> Vec<SuggestedGroup> {
    let mut groups = DesktopGroup::ALL.map(|category| SuggestedGroup {
        category,
        items: Vec::new(),
    });
    for entry in entries {
        let name = entry.path.file_name().unwrap_or_default();
        if name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db") {
            continue;
        }
        let extension = entry
            .path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let category = desktop_group(&entry, &extension);
        groups[category as usize].items.push(entry.path);
    }
    groups
        .into_iter()
        .filter(|group| !group.items.is_empty())
        .map(|mut group| {
            group.items.sort_unstable();
            group
        })
        .collect()
}

fn desktop_group(entry: &Entry, extension: &str) -> DesktopGroup {
    use DesktopGroup::*;
    let name = entry
        .path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let target = entry.shortcut.as_deref().unwrap_or_default();
    let runnable = matches!(extension, "lnk" | "url" | "exe" | "appref-ms");
    if game_target(target) || ((runnable || entry.folder) && game_name(&name)) {
        return Games;
    }
    if entry.folder {
        return match name.as_str() {
            "games" | "gry" => Games,
            "projects" | "projekty" => Projects,
            _ => Folders,
        };
    }
    // A folder shortcut can also live on the desktop. Its saved target is
    // classified as a name and never resolved by launching it.
    if extension == "lnk"
        && let target = Path::new(target)
        && target.is_absolute()
        && target.extension().is_none()
    {
        return Folders;
    }
    if extension.is_empty()
        && matches!(
            name.as_str(),
            "id_rsa" | "id_ed25519" | "id_ecdsa" | "id_dsa" | "id_ed25519_sk" | "id_ecdsa_sk"
        )
    {
        return Documents;
    }
    match extension {
        "lnk" | "exe" | "msi" | "msix" | "appx" | "appref-ms" => Programs,
        "txt" | "md" | "doc" | "docx" | "docm" | "odt" | "pdf" | "xls" | "xlsx" | "ods" | "ppt"
        | "pptx" | "odp" | "csv" | "rtf" | "epub" | "ppk" | "pub" | "pem" | "key" | "pfx"
        | "p12" | "crt" | "cer" | "csr" | "der" | "kdbx" | "psd" | "psb" | "afdesign"
        | "afphoto" | "afpub" | "ai" | "indd" | "idml" | "xcf" | "kra" | "ora" | "sketch"
        | "xd" | "aseprite" => Documents,
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "heic" | "bmp" | "tiff" | "tif"
        | "avif" | "dng" | "raw" | "cr2" | "cr3" | "nef" | "arw" => Photos,
        "sln" | "slnx" | "csproj" | "vcxproj" | "rs" | "py" | "ts" | "js" | "html" | "css"
        | "ipynb" | "blend" | "aep" | "prproj" | "drp" | "flp" | "uproject" | "godot"
        | "kicad_pro" | "dwg" | "fig" => Projects,
        _ => Other,
    }
}

fn game_target(target: &str) -> bool {
    let target = target.to_ascii_lowercase();
    if [
        "steam://rungameid",
        "steam://run/",
        "com.epicgames.launcher://apps",
        "goggalaxy://launch",
        "uplay://launch/",
        "origin://launchgame/",
        "minecraft://",
        "battlenet://",
    ]
    .iter()
    .any(|prefix| {
        target
            .split(|c: char| c.is_whitespace() || c == '"')
            .any(|part| part.starts_with(prefix))
    }) {
        return true;
    }
    let path = target.replace('\\', "/");
    if path.contains("/steam.exe") && path.split_whitespace().any(|arg| arg == "-applaunch") {
        return true;
    }
    if path.contains("/epicgameslauncher.exe") {
        return false;
    }
    if game_name(path.rsplit('/').next().unwrap_or_default()) {
        return true;
    }
    [
        "/steamapps/common/",
        "/epic games/",
        "/gog games/",
        "/xboxgames/",
        "/.minecraft/",
    ]
    .iter()
    .any(|folder| path.contains(folder))
}

fn game_name(name: &str) -> bool {
    let name: String = name.chars().filter(|ch| ch.is_alphanumeric()).collect();
    [
        "witcher3",
        "wiedzmin3",
        "wiedźmin3",
        "wardogs",
        "spectralauncher",
        "minecraft",
        "prismlauncher",
        "multimc",
        "curseforge",
        "roblox",
    ]
    .iter()
    .any(|needle| name.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_grouping_recognizes_game_shortcuts_and_project_files() {
        let fixtures = [
            ("A game.url", Some("steam://rungameid/100")),
            (
                "Another game.lnk",
                Some(r"C:\Steam\steamapps\common\Game\Game.exe"),
            ),
            ("Editor.lnk", Some(r"C:\Program Files\Editor\Editor.exe")),
            ("Invoice.PDF", None),
            ("Photo.jpg", None),
            ("Model.blend", None),
            ("The Witcher 3.lnk", None),
            ("Spectra Launcher.exe", None),
            ("Key.ppk", None),
            ("id_ed25519", None),
            ("Poster.psb", None),
            ("Layout.afdesign", None),
            ("Website.url", Some("https://example.com")),
            ("desktop.ini", None),
        ];
        let groups = suggested_groups(fixtures.map(|(path, target)| Entry {
            path: path.into(),
            folder: false,
            bytes: 0,
            newest: None,
            shortcut: target.map(str::to_owned),
            hidden: false,
        }));
        assert_eq!(
            groups
                .iter()
                .map(|group| group.category)
                .collect::<Vec<_>>(),
            [
                DesktopGroup::Games,
                DesktopGroup::Programs,
                DesktopGroup::Documents,
                DesktopGroup::Photos,
                DesktopGroup::Projects,
                DesktopGroup::Other
            ]
        );
        assert_eq!(groups[0].items.len(), 4);
        assert_eq!(groups[1].items, [PathBuf::from("Editor.lnk")]);
        assert_eq!(groups[2].items.len(), 5);
        assert_eq!(groups[4].items, [PathBuf::from("Model.blend")]);
        assert_eq!(groups[5].items, [PathBuf::from("Website.url")]);
    }

    #[test]
    fn wildcard_and_first_rule_match_case_insensitively() {
        let entry = Entry {
            path: "Invoice-March.PDF".into(),
            folder: false,
            bytes: 42,
            newest: None,
            shortcut: None,
            hidden: false,
        };
        let source = PathBuf::from("inbox");
        let rules = [
            Rule {
                source: source.clone(),
                target: "invoice".into(),
                filter: Filter {
                    wildcard: "invoice-*.pdf".into(),
                    ..Filter::default()
                },
            },
            Rule {
                source: source.clone(),
                target: "all".into(),
                filter: Filter::default(),
            },
        ];
        assert_eq!(
            route(&rules, &source, &entry, SystemTime::now()),
            Some("invoice")
        );
        assert!(glob_match("t?*.txt", "Text.TXT"));
        assert!(!glob_match("*.pdf", "Image.png"));
    }

    #[test]
    fn history_stays_at_the_root_and_a_new_visit_clears_forward_history() {
        let root = PathBuf::from("root");
        let mut history = FolderHistory::new(root.clone());
        history.up();
        assert_eq!(history.path(), root);
        history.open(root.join("one"));
        history.back();
        assert!(history.can_forward());
        history.open(root.join("two"));
        assert!(!history.can_forward());
        history.up();
        assert_eq!(history.path(), root);
    }

    #[test]
    fn shortcut_target_and_size_filters_apply_together() {
        let filter = Filter {
            kind: EntryKind::Shortcut,
            min_bytes: Some(12),
            max_bytes: Some(40),
            shortcut_target: "project".into(),
            ..Filter::default()
        };
        let mut entry = Entry {
            path: "Project.lnk".into(),
            folder: false,
            bytes: 24,
            newest: None,
            shortcut: Some("D:\\PROJECT\\plan.pdf".into()),
            hidden: false,
        };
        assert!(filter.matches(&entry, SystemTime::now()));
        entry.bytes = 41;
        assert!(!filter.matches(&entry, SystemTime::now()));
        entry.bytes = 24;
        entry.shortcut = None;
        assert!(!filter.matches(&entry, SystemTime::now()));
    }
}

use super::{App, Ole, system};
use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{Config, DebounceEventResult, Debouncer, NoCache, new_debouncer_opt};
use rustyfences::layout::ZoneContent;
use rustyfences::organize::{self, Entry, Source};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use windows::Win32::System::Ole::OleInitialize;

const WATCH_RETRY: Duration = Duration::from_secs(8);
const WATCH_VERIFICATION: Duration = Duration::from_secs(120);
const AGE_REFRESH: Duration = Duration::from_secs(30);

type Roots = BTreeMap<PathBuf, RecursiveMode>;

#[derive(Default)]
pub(super) struct Folder {
    pub entries: Vec<Entry>,
    pub note: Option<String>,
    pub scanned: Option<Instant>,
    pending: Option<u64>,
    dirty: bool,
    wants_shortcuts: bool,
}

impl Folder {
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }
}

struct Job {
    id: u64,
    source: Source,
    shortcuts: bool,
}

struct ScanResult {
    id: u64,
    source: Source,
    result: Result<Vec<Entry>, String>,
}

enum DirectoryEvent {
    Paths(Vec<PathBuf>),
    Rescan,
    Registered(Roots),
}

enum WatchCommand {
    Replace(Roots),
    Stop,
}

struct Monitor {
    tx: mpsc::Sender<WatchCommand>,
    rx: mpsc::Receiver<DirectoryEvent>,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = self.tx.send(WatchCommand::Stop);
    }
}

#[derive(Default)]
pub(super) struct FolderEngine {
    jobs: Option<(async_channel::Sender<Job>, mpsc::Receiver<ScanResult>)>,
    monitor: Option<Monitor>,
    requesting: Roots,
    registered: Roots,
    scan_id: u64,
}

impl Drop for FolderEngine {
    fn drop(&mut self) {
        if let Some((sender, _)) = &self.jobs {
            sender.close();
        }
    }
}

impl FolderEngine {
    fn submit(&mut self, source: Source, shortcuts: bool) -> Option<u64> {
        if self.jobs.is_none() {
            let (sender, jobs) = async_channel::bounded::<Job>(24);
            let (completed, receiver) = mpsc::channel();
            let mut workers = 0;
            for index in 0..2 {
                let jobs = jobs.clone();
                let completed = completed.clone();
                if std::thread::Builder::new()
                    .name(format!("RustyFences folder scan {index}"))
                    .spawn(move || {
                        let mut ole = None;
                        while let Ok(job) = jobs.recv_blocking() {
                            if jobs.is_closed() {
                                break;
                            }
                            // SAFETY: Only shortcut jobs need an STA. The guard stays on the
                            // worker that initializes it for the duration of all its COM calls.
                            let shortcut_support = job.shortcuts
                                && ole
                                    .get_or_insert_with(|| {
                                        unsafe { OleInitialize(None) }.ok().map(|()| Ole)
                                    })
                                    .is_some();
                            let result = if shortcut_support {
                                organize::scan_with_shortcuts(&job.source, system::shortcut_target)
                            } else {
                                organize::scan(&job.source)
                            }
                            .map_err(|error| error.to_string());
                            if completed
                                .send(ScanResult {
                                    id: job.id,
                                    source: job.source,
                                    result,
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .is_ok()
                {
                    workers += 1;
                }
            }
            if workers == 0 {
                return None;
            }
            self.jobs = Some((sender, receiver));
        }
        self.scan_id = self.scan_id.wrapping_add(1);
        let id = self.scan_id;
        self.jobs
            .as_ref()?
            .0
            .try_send(Job {
                id,
                source,
                shortcuts,
            })
            .ok()?;
        Some(id)
    }

    fn subscribe(&mut self, sources: &HashSet<Source>) {
        let mut roots = Roots::new();
        for source in sources {
            for (root, mode) in source_roots(source) {
                roots
                    .entry(root.to_owned())
                    .and_modify(|previous| {
                        if mode == RecursiveMode::Recursive {
                            *previous = mode;
                        }
                    })
                    .or_insert(mode);
            }
        }
        if self.requesting == roots {
            return;
        }
        self.requesting = roots;
        if self.requesting.is_empty() {
            self.monitor = None;
            self.registered.clear();
            return;
        }
        if self.monitor.is_none() {
            self.monitor = Monitor::new();
        }
        if let Some(monitor) = &self.monitor {
            let _ = monitor
                .tx
                .send(WatchCommand::Replace(self.requesting.clone()));
        }
    }

    fn registered(&self, source: &Source) -> bool {
        source_roots(source).all(|(path, mode)| {
            self.registered.get(path).is_some_and(|registered| {
                *registered == RecursiveMode::Recursive || mode == RecursiveMode::NonRecursive
            })
        })
    }
}

impl Monitor {
    fn new() -> Option<Self> {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("RustyFences directory subscriptions".into())
            .spawn(move || monitor(commands, events))
            .ok()?;
        Some(Self { tx, rx })
    }
}

fn monitor(commands: mpsc::Receiver<WatchCommand>, events: mpsc::Sender<DirectoryEvent>) {
    let recover = Arc::new(AtomicBool::new(false));
    let callback = events.clone();
    let needs_recovery = Arc::clone(&recover);
    let watcher: notify_debouncer_full::notify::Result<Debouncer<RecommendedWatcher, NoCache>> =
        new_debouncer_opt(
            Config::default().with_timeout(Duration::from_millis(180)),
            move |batch: DebounceEventResult| {
                let message = match batch {
                    Ok(events) if events.iter().all(|event| !event.need_rescan()) => {
                        DirectoryEvent::Paths(
                            events
                                .into_iter()
                                .flat_map(|event| event.event.paths)
                                .collect(),
                        )
                    }
                    _ => {
                        needs_recovery.store(true, Ordering::Relaxed);
                        DirectoryEvent::Rescan
                    }
                };
                let _ = callback.send(message);
            },
            NoCache,
        );
    let Ok(mut watcher) = watcher else {
        return;
    };
    let mut desired = Roots::new();
    let mut active = Roots::new();
    loop {
        match commands.recv_timeout(WATCH_RETRY) {
            Ok(WatchCommand::Replace(roots)) => desired = roots,
            Ok(WatchCommand::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let restart = recover.swap(false, Ordering::Relaxed);
        let previous = active.clone();
        active.retain(|root, mode| {
            if restart || desired.get(root) != Some(mode) {
                let _ = watcher.unwatch(root);
                false
            } else {
                true
            }
        });
        for (root, mode) in &desired {
            if !active.contains_key(root) && watcher.watch(root, *mode).is_ok() {
                active.insert(root.clone(), *mode);
            }
        }
        if previous != active || restart {
            let _ = events.send(DirectoryEvent::Registered(active.clone()));
        }
    }
}

fn source_roots(source: &Source) -> impl Iterator<Item = (&Path, RecursiveMode)> {
    let folder = |root, recursive| {
        (
            root,
            if recursive {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            },
        )
    };
    let direct = match source {
        Source::Folder(path) => Some(folder(path.as_path(), false)),
        Source::Smart(search, _) => Some(folder(search.root.as_path(), search.recursive)),
        Source::Files(_) => None,
    };
    let references: &[PathBuf] = match source {
        Source::Files(paths) => paths,
        _ => &[],
    };
    direct.into_iter().chain(
        references
            .iter()
            .filter_map(|path| path.parent())
            .map(move |path| folder(path, false)),
    )
}

fn matching_path(source: &Source, path: &Path) -> bool {
    use super::paths::comparison;
    let event = comparison(path);
    let same_folder = |root: &Path, recursive| {
        let root = comparison(root);
        event == root
            || root.starts_with(&event)
            || if recursive {
                event.starts_with(&root)
            } else {
                event.parent() == Some(root.as_path())
            }
    };
    match source {
        Source::Folder(root) => same_folder(root, false),
        Source::Smart(search, _) => same_folder(&search.root, search.recursive),
        Source::Files(paths) => paths
            .iter()
            .any(|path| comparison(path).starts_with(&event)),
    }
}

impl App {
    pub(super) fn refresh_folders(&mut self) {
        let mut sources: HashSet<_> = self
            .panels
            .iter()
            .filter_map(|panel| self.source(self.layout.zone(self.active(&panel.id))?))
            .collect();
        sources.extend(
            self.layout
                .rules
                .iter()
                .map(|rule| Source::Folder(rule.source.clone())),
        );
        for owner in self
            .layout
            .zones
            .iter()
            .filter(|zone| zone.style.hide_empty || self.interaction.hide_grouped_desktop_icons)
        {
            let tabs = self
                .layout
                .stack(&owner.id)
                .map_or(std::slice::from_ref(&owner.id), |stack| {
                    stack.tabs.as_slice()
                });
            sources.extend(tabs.iter().filter_map(|tab| {
                let zone = self.layout.zone(tab)?;
                if owner.style.hide_empty || matches!(&zone.content, ZoneContent::Group { .. }) {
                    self.source(zone)
                } else {
                    None
                }
            }));
        }
        self.folders.retain(|source, _| sources.contains(source));
        self.folder_engine.subscribe(&sources);
        let now = Instant::now();
        for source in sources {
            let shortcuts =
                match &source {
                    Source::Smart(search, _) => !search.filter.shortcut_target.is_empty(),
                    Source::Folder(root) => self.layout.rules.iter().any(|rule| {
                        &rule.source == root && !rule.filter.shortcut_target.is_empty()
                    }),
                    Source::Files(_) => false,
                };
            let time_dependent = match &source {
                Source::Smart(search, _) => search.filter.days.is_some(),
                Source::Folder(path) => self
                    .layout
                    .rules
                    .iter()
                    .any(|rule| &rule.source == path && rule.filter.days.is_some()),
                Source::Files(_) => false,
            };
            let interval = if !self.folder_engine.registered(&source) {
                WATCH_RETRY
            } else if time_dependent {
                AGE_REFRESH
            } else {
                WATCH_VERIFICATION
            };
            let folder = self.folders.entry(source.clone()).or_default();
            if folder.wants_shortcuts != shortcuts {
                folder.dirty = true;
                folder.wants_shortcuts = shortcuts;
            }
            if folder.pending.is_some()
                || !folder.dirty
                    && folder
                        .scanned
                        .is_some_and(|at| now.duration_since(at) < interval)
            {
                continue;
            }
            folder.pending = self.folder_engine.submit(source, shortcuts);
            folder.dirty = folder.pending.is_none();
        }
    }

    pub(super) fn collect_folders(&mut self, now: Instant) -> (bool, bool) {
        let mut invalidate = false;
        let mut changed_icons = false;
        if let Some(monitor) = &self.folder_engine.monitor {
            while let Ok(event) = monitor.rx.try_recv() {
                match event {
                    DirectoryEvent::Registered(roots) => {
                        let previous = std::mem::replace(&mut self.folder_engine.registered, roots);
                        for (source, folder) in &mut self.folders {
                            if self.folder_engine.registered(source)
                                && source_roots(source).any(|(path, mode)| {
                                    previous.get(path).is_none_or(|old| {
                                        *old != RecursiveMode::Recursive && *old != mode
                                    })
                                })
                            {
                                folder.invalidate();
                                invalidate = true;
                            }
                        }
                    }
                    DirectoryEvent::Rescan => {
                        self.folder_engine.registered.clear();
                        for folder in self.folders.values_mut() {
                            folder.invalidate();
                        }
                        invalidate = true;
                    }
                    DirectoryEvent::Paths(paths) => {
                        changed_icons |= super::icons::invalidate(&paths);
                        for (source, folder) in &mut self.folders {
                            if paths.iter().any(|path| matching_path(source, path)) {
                                folder.invalidate();
                                invalidate = true;
                            }
                        }
                    }
                }
            }
        }
        let mut changed = false;
        if let Some((_, results)) = &self.folder_engine.jobs {
            while let Ok(result) = results.try_recv() {
                let Some(folder) = self
                    .folders
                    .get_mut(&result.source)
                    .filter(|folder| folder.pending == Some(result.id))
                else {
                    continue;
                };
                folder.pending = None;
                let first = folder.scanned.replace(now).is_none();
                let (entries, note) = match result.result {
                    Ok(entries) => (entries, None),
                    Err(error) => (Vec::new(), Some(error)),
                };
                let entries_changed = entries != folder.entries;
                if matches!(result.source, Source::Files(_)) && entries_changed {
                    self.desktop_files.invalidate();
                }
                changed |= first || entries_changed || note != folder.note;
                folder.entries = entries;
                folder.note = note;
                invalidate = true;
            }
        }
        if changed {
            self.update_assignments();
            self.sync_visibility();
        }
        if invalidate || changed {
            self.refresh_folders();
        }
        (changed, changed_icons)
    }
}

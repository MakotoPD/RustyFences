mod desktop_icons;
mod desktops;
mod features;
mod file_operations;
mod folders;
mod frame_clock;
mod glass;
mod icons;
mod interface;
mod locale;
mod menu;
mod organizer_ui;
mod paths;
mod pdf_thumbnail;
mod preview;
mod rename;
mod script;
mod selection;
mod shell_menu;
mod system;
#[cfg(test)]
mod tests;
mod tooltip;
mod view;
mod window;

use menu::{Mark, Row};
use rustyfences::date_group::DateBucket;
use rustyfences::layout::{
    Appearance, Bounds, Icon, Interaction, ItemView, Layout, Material, SortOrder, Style, Zone,
    ZoneContent,
};
use rustyfences::organize::{self, Entry, Filter, FolderHistory, Rule, SmartSearch, Source};
use rustyfences::placement::{Edge, ItemSection, Scroll};
use selection::{Modifiers, Release, Selection};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, atomic::AtomicBool, mpsc};
use std::time::{Duration, Instant, SystemTime};
use system::{Look, cursor, dpi, px};
use view::{DropMode, HEADER, Hit, Portal, Scene, ScrollFrame, Tab, Widget};
use window::{Command, Event};
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, ReleaseMutex, WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub use pdf_thumbnail::run as pdf_thumbnail;

const MIN_WIDTH: u32 = 210;
const MIN_HEIGHT: u32 = 120;

struct Ole;
impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: This guard is constructed only after successful OleInitialize on this thread.
        unsafe {
            OleUninitialize();
        }
    }
}

struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: This thread owns the mutex and handle until the guard is dropped.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn report(owner: Option<HWND>, error: &str) {
    eprintln!("RustyFences: {error}");
    let text = system::wide(error);
    // SAFETY: The input strings stay null-terminated and live through the modal call.
    unsafe {
        MessageBoxW(
            owner,
            PCWSTR(text.as_ptr()),
            w!("RustyFences"),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn args(args: &[OsString]) -> Result<(Command, Look), String> {
    let mut command = Command::Open;
    let mut look = Look::default();
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--create-fence") => {
                let mut coordinate = || {
                    args.next()
                        .and_then(|arg| arg.to_str()?.parse().ok())
                        .ok_or("--create-fence requires two screen coordinates.")
                };
                command = Command::Create(POINT {
                    x: coordinate()?,
                    y: coordinate()?,
                });
            }
            Some("--draw-fence") => command = Command::Draw,
            Some("--settings") => command = Command::Settings,
            Some("--peek") => command = Command::Peek,
            Some("--toggle-fences") => command = Command::ToggleHidden,
            Some("--desktop-double-click") => command = Command::DesktopClick,
            Some("--undo") => command = Command::Undo,
            Some("--redo") => command = Command::Redo,
            Some("--hide-fences") => command = Command::Hide,
            Some("--show-fences") => command = Command::Show,
            Some("--select-fences") => command = Command::SelectFences,
            Some("--quit") => command = Command::Quit,
            Some("--uninstall") => command = Command::PrepareUninstall,
            Some("--theme") => {
                if let Some(theme) = args.peek().and_then(|arg| arg.to_str())
                    && matches!(theme, "light" | "dark" | "black")
                {
                    look.theme = theme.into();
                    args.next();
                } else if args.peek().is_some_and(|arg| *arg == "system") {
                    args.next();
                }
            }
            Some("--lang") => {
                if let Some(language) = args.peek().and_then(|arg| arg.to_str())
                    && !language.starts_with('-')
                {
                    look.language = language.into();
                    args.next();
                }
            }
            _ => {}
        }
    }
    Ok((command, look))
}

pub fn run(args_os: &[OsString]) -> Result<(), String> {
    let (command, mut look) = args(args_os)?;
    let path = if matches!(command, Command::PrepareUninstall) {
        let directory = system::config_directory()?;
        match directory.canonicalize() {
            Ok(directory) => directory.join("layout.json"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("{}: {error}", directory.display())),
        }
    } else {
        system::config_path()?
    };
    let mut identity = DefaultHasher::new();
    path.as_os_str()
        .to_string_lossy()
        .to_lowercase()
        .hash(&mut identity);
    let identity = identity.finish();
    let name = system::wide(format!("Local\\RustyFences.{identity:016x}"));
    let class = system::wide(format!("RustyFences.Controller.{identity:016x}"));
    if matches!(command, Command::PrepareUninstall) {
        return prepare_uninstall(PCWSTR(class.as_ptr()));
    }
    if matches!(
        command,
        Command::ToggleHidden | Command::DesktopClick | Command::Hide | Command::Quit
    ) {
        // SAFETY: The profile-specific controller class is terminated and Win32 only looks it up.
        if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }
            && !window::send(hwnd, command)
            && !matches!(command, Command::DesktopClick)
        {
            return Err("The running instance did not accept the request.".into());
        }
        return Ok(());
    }
    // SAFETY: The name is null-terminated, there are no custom security attributes, and
    // this process explicitly waits for ownership before it loads or saves the layout.
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
        .map_err(|error| error.to_string())?;
    let mut instance = None;
    for _ in 0..50 {
        // SAFETY: handle is live and class is null-terminated for FindWindowW.
        match unsafe { WaitForSingleObject(handle, 40) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => {
                instance = Some(Instance(handle));
                break;
            }
            WAIT_TIMEOUT => {
                if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) } {
                    let sent = window::send(hwnd, command);
                    // SAFETY: We never acquired ownership of the mutex on this path.
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                    return if sent {
                        Ok(())
                    } else {
                        Err("The running instance did not accept the request.".into())
                    };
                }
            }
            _ => break,
        }
    }
    let Some(_instance) = instance else {
        // SAFETY: We did not acquire the mutex and no guard owns the handle.
        unsafe {
            let _ = CloseHandle(handle);
        }
        return Err("The running instance is still starting.".into());
    };
    let layout = system::load(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    // SAFETY: This is before any windows are created. The UI thread balances OLE init via its guard.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None).map_err(|error| error.to_string())?;
    }
    let _ole = Ole;
    let mut look_file = system::LookFile::new().with_language(look.language.clone());
    if let Some(new) = look_file.refresh() {
        look = new;
    }
    window::register(&class).map_err(|error| error.to_string())?;
    let control = window::controller(&class).map_err(|error| error.to_string())?;
    let mut app = App::new(control, path, layout, look, look_file);
    app.desktop_watch = true;
    app.daily_backup = true;
    app.poll_desktops();
    app.frame_clock = frame_clock::Clock::spawn(control);
    window::tray(control, true);
    window::hotkeys(control, true);
    app.reconcile()?;
    app.command(command)?;
    // SAFETY: The timer posts only to our live controller, with no registered callback.
    if unsafe { SetTimer(Some(control), 1, 24, None) } == 0 {
        return Err("The fence timer could not start.".into());
    }
    let mut msg = MSG::default();
    loop {
        // SAFETY: msg is a writable MSG. This pump runs on the thread that owns the windows.
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
        if status <= 0 {
            return if status == 0 {
                Ok(())
            } else {
                Err(windows::core::Error::from_thread().to_string())
            };
        }
        // SAFETY: GetMessage supplied a valid message for this thread.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Some(event) = window::next() {
            if let Err(error) = app.handle(event) {
                report(Some(control), &error);
            }
        }
    }
}

fn prepare_uninstall(class: PCWSTR) -> Result<(), String> {
    // SAFETY: class is a live terminated name. Windows writes the PID into our local buffer.
    let (hwnd, pid) = unsafe {
        let Ok(hwnd) = FindWindowW(class, PCWSTR::null()) else {
            return Ok(());
        };
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 {
            return Ok(());
        }
        (hwnd, pid)
    };
    // SAFETY: Request only synchronization access to the profile's controller process.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }
        .map_err(|error| error.to_string())?;
    let sent = window::send(hwnd, Command::PrepareUninstall);
    // SAFETY: This temporary owned handle stays live until the wait finishes and is closed once.
    let result = unsafe {
        let waited = WaitForSingleObject(process, if sent { 100_000 } else { 0 });
        let _ = CloseHandle(process);
        waited
    };
    if result == WAIT_OBJECT_0 {
        Ok(())
    } else {
        Err("RustyFences could not finish shutting down before removal.".into())
    }
}

pub fn current_config() -> Result<Layout, String> {
    let path = system::config_path()?;
    system::load(&path).map_err(|error| format!("{}: {error}", path.display()))
}

struct Panel {
    id: String,
    hwnd: HWND,
    full: Bounds,
    shown: Bounds,
    edge: Option<Edge>,
    rolled: bool,
    dock_open: bool,
    title_hot: bool,
    dpi: u32,
    progress: f32,
    open: bool,
    armed: bool,
    hover_started: Option<Instant>,
    hover_lost: Option<Instant>,
    material: Option<(Material, bool)>,
    has_backdrop: bool,
    backdrop: Option<glass::Backdrop>,
    glass_failed: bool,
    layered: bool,
}

impl Panel {
    fn place(&self) {
        system::place(self.hwnd, self.shown);
        if let Some(glass) = &self.backdrop {
            system::place(glass.hwnd(), self.shown);
        }
    }

    fn update_material(&mut self, material: Material, dark: bool) {
        if !self.layered || self.material == Some((material, dark)) {
            return;
        }
        let previous = self.material;
        self.material = Some((material, dark));
        if previous.is_some_and(|(previous, _)| previous == material)
            && let Some(backdrop) = &self.backdrop
        {
            backdrop.update(dark, self.dpi);
            return;
        }
        self.backdrop = None;
        self.has_backdrop = false;
        if material == Material::LiquidGlass && !self.glass_failed {
            if let Some(glass) =
                glass::Backdrop::new(self.hwnd, self.shown, material, dark, self.dpi)
            {
                self.backdrop = Some(glass);
                return;
            }
            self.glass_failed = true;
        }
        let fallback = if material == Material::LiquidGlass {
            Material::Blur
        } else {
            material
        };
        self.backdrop = glass::Backdrop::new(self.hwnd, self.shown, fallback, dark, self.dpi);
        self.has_backdrop = self.backdrop.is_some();
        if material != Material::LiquidGlass {
            self.glass_failed = false;
        }
    }

    fn sync_material(&mut self, material: Material, dark: bool) -> bool {
        let previous = self.material;
        let ready = self.has_backdrop;
        let failed = self
            .backdrop
            .as_ref()
            .is_some_and(|backdrop| backdrop.failed());
        if failed {
            self.glass_failed = true;
            self.material = None;
        }
        self.update_material(material, dark);
        self.has_backdrop = self
            .backdrop
            .as_ref()
            .is_some_and(|backdrop| backdrop.ready());
        failed || previous != self.material || ready != self.has_backdrop
    }

    fn use_gdi(&mut self) {
        self.backdrop = None;
        self.has_backdrop = false;
        self.layered = false;
        glass::discard_bitmap(self.hwnd);
        window::no_layer(self.hwnd);
    }

    fn compact(&self) -> Option<Edge> {
        if self.progress < 0.27 {
            self.roll_edge()
        } else {
            None
        }
    }

    fn strip(&self) -> Bounds {
        self.roll_edge()
            .map(|edge| edge.strip(self.full, px(HEADER, self.dpi), px(174, self.dpi)))
            .unwrap_or(self.full)
    }

    fn roll_edge(&self) -> Option<Edge> {
        if self.progress < 1. {
            return self.edge.or(Some(Edge::Top));
        }
        self.foldable_edge()
    }

    fn foldable_edge(&self) -> Option<Edge> {
        self.edge
            .filter(|_| !self.dock_open)
            .or(self.rolled.then_some(Edge::Top))
    }
}

struct Drag {
    hwnd: HWND,
    start: POINT,
    base: Bounds,
    resize: bool,
    tab: Option<String>,
    moved: bool,
    companions: Vec<(HWND, Bounds)>,
}

impl Drag {
    fn includes(&self, hwnd: HWND) -> bool {
        self.hwnd == hwnd || self.companions.iter().any(|(window, _)| *window == hwnd)
    }
}
struct ReferenceDrag {
    hwnd: HWND,
    start: POINT,
    id: String,
    path: PathBuf,
    release: Release,
    open_on_release: bool,
    tried_ole: bool,
}
struct Marquee {
    hwnd: HWND,
    start: POINT,
    base: HashSet<PathBuf>,
    modifiers: Modifiers,
}
struct ScrollDrag {
    hwnd: HWND,
    grab: i32,
    last_y: Option<i32>,
}

struct Drawing {
    hwnd: HWND,
    area: Bounds,
    start: Option<POINT>,
    select: bool,
}

#[derive(Clone, Copy)]
enum Navigate {
    Back,
    Forward,
    Up,
}

#[derive(Clone, Copy)]
enum SmartPreset {
    Recent,
    Large,
    Images,
    Pdf,
    Custom,
}

#[derive(Clone)]
enum Action {
    Create,
    Draw,
    SelectFences,
    Quit,
    Rename,
    Remove,
    Detach,
    Merge(String),
    Tab(String),
    CustomIcon,
    AutoIcon,
    NoIcon,
    Color,
    ResetColor,
    View(ItemView),
    Names(Option<bool>),
    Settings,
    FenceOptions,
    Folder,
    NewFolder,
    Smart(SmartPreset),
    Filter,
    Navigate(Navigate),
    Explorer(PathBuf),
    Rule(PathBuf),
    NewRule,
    ClearRules,
    ManageRules,
    OrganizeDesktop,
    OrganizeFolder,
    EditSmart,
    PortalCopyDrop,
    PortalMoveDrop,
    PortalRecycle,
    RecycleItems(Vec<PathBuf>),
    ToggleEmptyFences,
    Undo,
    Redo,
    SaveSnapshot,
    RestoreSnapshot,
    Import,
    Export,
    ToggleHidden,
    KeepVisible,
    Peek,
    Roll,
    Lock,
    Fit,
    SmallIcons,
    LargeIcons,
    NewNote,
    NewClock,
    NewScript,
    EditScript,
    RunScript,
    StopScript,
    EditNote,
    Desktop(Option<[u8; 16]>),
    MoveReferences { paths: Vec<PathBuf>, target: String },
    CopyItems(Vec<PathBuf>),
    ItemProperties(PathBuf),
    ShellMenu(Vec<PathBuf>),
    PasteReferences,
    Open(PathBuf),
    OpenFolderTab(PathBuf),
    RenameItem(PathBuf),
    SwapDisplays(Bounds, Bounds),
    SaveDisplayProfile,
    RestoreDisplayProfile,
    RemoveItems(Vec<PathBuf>),
    Sort(SortOrder),
    ReverseSort,
    GroupDate,
    FoldersFirst,
}

struct App {
    control: HWND,
    path: PathBuf,
    layout: Layout,
    recorded: Layout,
    undo: VecDeque<HistoryStep>,
    redo: Vec<HistoryStep>,
    host_look: Look,
    look: Look,
    look_file: system::LookFile,
    panels: Vec<Panel>,
    scroll: HashMap<String, Scroll>,
    scripts: HashMap<String, script::ScriptRun>,
    scroll_drag: Option<ScrollDrag>,
    selections: HashMap<String, Rc<RefCell<Selection>>>,
    selected_fences: HashSet<String>,
    marquee: Option<Marquee>,
    interaction: Interaction,
    pending_char: Option<(HWND, u16)>,
    portals: HashMap<String, FolderHistory>,
    filters: HashMap<String, String>,
    assignments: HashMap<String, Vec<PathBuf>>,
    hidden: bool,
    reveal_empty: bool,
    tab_hover: Option<(HWND, String, Instant)>,
    peeking: bool,
    desktops: desktops::Desktops,
    desktop_tx: mpsc::Sender<desktops::Desktops>,
    desktop_rx: mpsc::Receiver<desktops::Desktops>,
    desktop_pending: bool,
    desktop_watch: bool,
    desktop_icons: desktop_icons::DesktopIcons,
    daily_backup: bool,
    backup_date: Option<String>,
    drag: Option<Drag>,
    guides: window::Guides,
    tooltip: tooltip::Tooltip,
    reference_drag: Option<ReferenceDrag>,
    drawing: Option<Drawing>,
    editor: Option<rename::Editor>,
    header_press: Option<(HWND, Hit)>,
    last_tick: Instant,
    frame_clock: Option<frame_clock::Clock>,
    frame_pending: bool,
    last_desktop: Instant,
    last_refresh: Instant,
    dirty: bool,
    next_id: u64,
    folders: HashMap<Source, folders::Folder>,
    folder_engine: folders::FolderEngine,
    portal_tx: mpsc::Sender<file_operations::Outcome>,
    portal_rx: mpsc::Receiver<file_operations::Outcome>,
    portal_busy: Arc<AtomicBool>,
    exit_pending: bool,
    desktop_suggestions: Option<organizer_ui::PendingSuggestions>,
}

struct HistoryStep {
    layout: Layout,
    rename: Option<(PathBuf, PathBuf)>,
}

impl Drop for App {
    fn drop(&mut self) {
        self.desktop_icons.clear();
        self.tooltip = Default::default();
        self.editor.take();
        self.frame_clock.take();
        if let Some(drawing) = self.drawing.take() {
            window::destroy(drawing.hwnd, false);
        }
        for panel in &mut self.panels {
            panel.backdrop = None;
            window::destroy(panel.hwnd, true);
        }
        window::tray(self.control, false);
        window::hotkeys(self.control, false);
        window::destroy(self.control, false);
    }
}

impl App {
    fn new(
        control: HWND,
        path: PathBuf,
        mut layout: Layout,
        host_look: Look,
        look_file: system::LookFile,
    ) -> Self {
        let (portal_tx, portal_rx) = mpsc::channel();
        let (desktop_tx, desktop_rx) = mpsc::channel();
        let now = Instant::now();
        let appearance = layout.appearance();
        let interaction = appearance.interaction;
        let look = host_look.resolved(&appearance);
        look.apply_glass();
        let desktop_icons =
            desktop_icons::DesktopIcons::new(look_file.desktop_icons_path(), control);
        layout.appearance = Some(appearance);
        Self {
            control,
            path,
            recorded: layout.clone(),
            layout,
            undo: VecDeque::new(),
            redo: Vec::new(),
            host_look,
            look,
            look_file,
            panels: Vec::new(),
            scroll: HashMap::new(),
            scripts: HashMap::new(),
            scroll_drag: None,
            selections: HashMap::new(),
            selected_fences: HashSet::new(),
            marquee: None,
            interaction,
            pending_char: None,
            portals: HashMap::new(),
            filters: HashMap::new(),
            assignments: HashMap::new(),
            hidden: false,
            reveal_empty: false,
            tab_hover: None,
            peeking: false,
            desktops: desktops::Desktops::default(),
            desktop_tx,
            desktop_rx,
            desktop_pending: false,
            desktop_watch: false,
            desktop_icons,
            daily_backup: false,
            backup_date: None,
            drag: None,
            guides: window::Guides::default(),
            tooltip: tooltip::Tooltip::default(),
            reference_drag: None,
            drawing: None,
            editor: None,
            header_press: None,
            last_tick: now,
            frame_clock: None,
            frame_pending: false,
            last_desktop: now,
            last_refresh: now,
            dirty: false,
            next_id: 1,
            folders: HashMap::new(),
            folder_engine: folders::FolderEngine::default(),
            portal_tx,
            portal_rx,
            portal_busy: Arc::new(AtomicBool::new(false)),
            exit_pending: false,
            desktop_suggestions: None,
        }
    }

    fn save(&mut self) -> Result<(), String> {
        if self.layout != self.recorded {
            if self.daily_backup && self.path.is_file() {
                let (_, date) = system::clock_text();
                if self.backup_date.as_deref() != Some(&date) {
                    let path = self
                        .path
                        .with_file_name("snapshots")
                        .join(format!("Automatic {date}.json"));
                    match if path.is_file() {
                        Ok(())
                    } else {
                        system::save(&path, &self.recorded)
                    } {
                        Ok(()) => self.backup_date = Some(date),
                        Err(error) => eprintln!("RustyFences backup: {error}"),
                    }
                }
            }
            let previous = std::mem::replace(&mut self.recorded, self.layout.clone());
            self.push_undo(previous, None);
            self.redo.clear();
        }
        self.write_layout()
    }

    fn write_layout(&mut self) -> Result<(), String> {
        self.dirty = true;
        system::save(&self.path, &self.layout)?;
        self.dirty = false;
        self.refresh_desktop_icons();
        Ok(())
    }

    fn load_layout_state(&mut self, layout: Layout) -> Result<(), String> {
        self.layout = layout;
        self.recorded = self.layout.clone();
        self.dirty = false;
        self.scroll.clear();
        self.scripts.clear();
        self.selections.clear();
        self.selected_fences.clear();
        self.portals.clear();
        self.filters.clear();
        self.folders.clear();
        self.refresh_look();
        self.update_assignments();
        self.recreate_panels()
    }

    fn recreate_panels(&mut self) -> Result<(), String> {
        self.editor.take();
        self.drag = None;
        self.guides.hide();
        self.reference_drag = None;
        self.scroll_drag = None;
        self.marquee = None;
        self.pending_char = None;
        for mut panel in self.panels.drain(..) {
            panel.backdrop = None;
            window::destroy(panel.hwnd, true);
        }
        self.reconcile()
    }

    fn poll_desktops(&mut self) {
        if self.desktop_watch && !self.desktop_pending {
            self.desktop_pending = true;
            let tx = self.desktop_tx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(desktops::Desktops::read());
            });
        }
    }

    fn on_desktop(&self, id: &str) -> bool {
        self.desktops
            .allows(self.layout.zone(id).and_then(|zone| zone.desktop))
    }

    fn is_visible(&self, id: &str) -> bool {
        self.on_desktop(id)
            && (!self.hidden || self.layout.zone(id).is_some_and(|zone| zone.keep_visible))
            && (self.reveal_empty || self.peeking || !self.hides_when_empty(id))
    }

    fn hides_when_empty(&self, id: &str) -> bool {
        let Some(owner) = self.layout.zone(id).filter(|zone| zone.style.hide_empty) else {
            return false;
        };
        let tabs = self
            .layout
            .stack(id)
            .map_or(std::slice::from_ref(&owner.id), |stack| {
                stack.tabs.as_slice()
            });
        tabs.iter()
            .filter_map(|tab| self.layout.zone(tab))
            .all(|zone| match &zone.content {
                ZoneContent::Group { .. }
                | ZoneContent::Folder { .. }
                | ZoneContent::Smart { .. } => self
                    .source(zone)
                    .is_none_or(|source| self.source_is_empty(&source)),
                _ => false,
            })
    }

    fn source_is_empty(&self, source: &Source) -> bool {
        self.folders.get(source).is_some_and(|folder| {
            folder.scanned.is_some()
                && folder.note.is_none()
                && folder
                    .entries
                    .iter()
                    .all(|entry| entry.hidden && !self.interaction.show_hidden_files)
        })
    }

    fn undo(&mut self) -> Result<(), String> {
        self.change_history(true)
    }

    fn redo(&mut self) -> Result<(), String> {
        self.change_history(false)
    }

    fn push_undo(&mut self, layout: Layout, rename: Option<(PathBuf, PathBuf)>) {
        if self.undo.len() == 20 {
            self.undo.pop_front();
        }
        self.undo.push_back(HistoryStep { layout, rename });
    }

    fn change_history(&mut self, undo: bool) -> Result<(), String> {
        let Some(step) = (if undo {
            self.undo.back()
        } else {
            self.redo.last()
        }) else {
            return Ok(());
        };
        let reverse = step
            .rename
            .as_ref()
            .map(|(from, to)| (to.as_path(), from.as_path()));
        self.persist_change(&step.layout, reverse)?;
        let former = self.layout.clone();
        let step = if undo {
            self.undo.pop_back()
        } else {
            self.redo.pop()
        }
        .expect("history entry persisted");
        let reverse = step.rename.map(|(from, to)| (to, from));
        if undo {
            self.redo.push(HistoryStep {
                layout: former,
                rename: reverse,
            });
        } else {
            self.push_undo(former, reverse);
        }
        self.load_layout_state(step.layout)
    }

    fn persist_change(
        &self,
        layout: &Layout,
        rename: Option<(&Path, &Path)>,
    ) -> Result<(), String> {
        if let Some((from, to)) = rename {
            system::rename_path(from, to)?;
        }
        if let Err(error) = system::save(&self.path, layout) {
            if let Some((from, to)) = rename
                && let Err(rollback) = system::rename_path(to, from)
            {
                return Err(format!("{error}\n{rollback}"));
            }
            return Err(error);
        }
        Ok(())
    }

    fn active(&self, owner: &str) -> &str {
        self.layout
            .stack(owner)
            .map(|stack| stack.active.as_str())
            .unwrap_or_else(|| self.layout.zone(owner).expect("panel owner").id.as_str())
    }

    fn index(&self, hwnd: HWND) -> Option<usize> {
        self.panels.iter().position(|panel| panel.hwnd == hwnd)
    }

    fn reconcile(&mut self) -> Result<(), String> {
        let owners: Vec<_> = self
            .layout
            .zones
            .iter()
            .filter(|zone| {
                self.layout
                    .stack(&zone.id)
                    .is_none_or(|stack| stack.owner() == zone.id)
            })
            .map(|zone| zone.id.clone())
            .collect();
        self.panels.retain_mut(|panel| {
            let keep = owners.contains(&panel.id);
            if !keep {
                panel.backdrop = None;
                window::destroy(panel.hwnd, true);
            }
            keep
        });
        for owner in owners {
            if !self.panels.iter().any(|panel| panel.id == owner) {
                self.add_panel(&owner)?;
            }
        }
        for index in 0..self.panels.len() {
            self.draw(index);
        }
        self.sync_visibility();
        self.refresh_folders();
        Ok(())
    }

    fn add_panel(&mut self, owner: &str) -> Result<(), String> {
        let zone = self.layout.zone(owner).expect("panel owner");
        let area = system::work_for(zone.bounds);
        let full = place_zone(zone.bounds, zone.dock, area, 96);
        let hwnd = window::fence(full).map_err(|error| error.to_string())?;
        let dpi = dpi(hwnd);
        let full = place_zone(zone.bounds, zone.dock, area, dpi);
        let edge = zone
            .dock
            .filter(|_| !zone.dock_open)
            .or(zone.rolled.then_some(Edge::Top));
        let shown = edge
            .map(|edge| edge.strip(full, px(HEADER, dpi), px(174, dpi)))
            .unwrap_or(full);
        self.panels.push(Panel {
            id: zone.id.clone(),
            hwnd,
            full,
            shown,
            edge: zone.dock,
            rolled: zone.rolled,
            dock_open: zone.dock_open,
            title_hot: false,
            dpi,
            progress: if edge.is_some() { 0. } else { 1. },
            open: edge.is_none(),
            armed: true,
            hover_started: None,
            hover_lost: None,
            material: None,
            has_backdrop: false,
            backdrop: None,
            glass_failed: false,
            layered: true,
        });
        system::place(hwnd, shown);
        let index = self.panels.len() - 1;
        self.draw(index);
        let scene = window::scene(hwnd).expect("first frame scene");
        let client = view::client(hwnd);
        let software = glass::paint(hwnd, client, &scene).is_err();
        if software {
            self.panels[index].use_gdi();
            self.draw(index);
        }
        // SAFETY: hwnd belongs to this UI thread. The first layered frame was submitted
        // while hidden, before showing the window or starting a companion backdrop.
        unsafe {
            if self.is_visible(owner) {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            if software {
                let _ = windows::Win32::Graphics::Gdi::UpdateWindow(hwnd);
            }
        }
        Ok(())
    }

    fn anchor(&self) {
        if self.peeking {
            return;
        }
        let windows: Vec<_> = self
            .panels
            .iter()
            .filter(|panel| self.is_visible(&panel.id))
            .flat_map(|panel| {
                std::iter::once(panel.hwnd)
                    .chain(panel.backdrop.as_ref().map(glass::Backdrop::hwnd))
            })
            .collect();
        system::sync_desktop(&windows, system::scratch_preview_property().as_deref());
    }

    fn source(&self, zone: &Zone) -> Option<Source> {
        match &zone.content {
            ZoneContent::Folder { path } => Some(Source::Folder(
                self.portals
                    .get(&zone.id)
                    .filter(|visit| visit.root() == path)
                    .map_or_else(|| path.clone(), |visit| visit.path().to_owned()),
            )),
            ZoneContent::Smart { search } => Some(Source::Smart(
                search.clone(),
                self.interaction.show_hidden_files,
            )),
            ZoneContent::Group { items } => {
                let paths = organize::references(
                    items
                        .iter()
                        .chain(self.assignments.get(&zone.id).into_iter().flatten()),
                );
                (!paths.is_empty()).then_some(Source::Files(paths))
            }
            _ => None,
        }
    }

    fn update_assignments(&mut self) {
        self.assignments.clear();
        let now = SystemTime::now();
        let mut assigned: HashSet<_> = self
            .layout
            .rule_exclusions
            .iter()
            .map(|path| paths::comparison(path))
            .collect();
        for zone in &self.layout.zones {
            if let ZoneContent::Group { items } = &zone.content {
                assigned.extend(items.iter().map(|path| paths::comparison(path)));
            }
        }
        let sources: HashSet<_> = self.layout.rules.iter().map(|rule| &rule.source).collect();
        for source in sources {
            if let Some(folder) = self.folders.get(&Source::Folder(source.clone())) {
                for item in &folder.entries {
                    if let Some(target) = organize::route(&self.layout.rules, source, item, now)
                        && assigned.insert(paths::comparison(&item.path))
                    {
                        self.assignments
                            .entry(target.to_owned())
                            .or_default()
                            .push(item.path.clone());
                    }
                }
            }
        }
        for paths in self.assignments.values_mut() {
            paths.sort();
        }
    }

    fn draw(&mut self, index: usize) {
        let panel = &self.panels[index];
        let active = self.active(&panel.id);
        let zone = self.layout.zone(active).expect("active zone exists");
        let style = zone.style;
        let ids = self
            .layout
            .stack(&panel.id)
            .map(|stack| stack.tabs.as_slice())
            .unwrap_or(std::slice::from_ref(&panel.id));
        let tabs: Vec<_> = ids
            .iter()
            .filter_map(|id| self.layout.zone(id))
            .map(|zone| Tab {
                id: zone.id.clone(),
                title: zone.title.clone(),
                icon: zone.style.icon,
                image: zone.title_icon.clone().or_else(|| {
                    if !zone.style.auto_title_icon {
                        return None;
                    }
                    match &zone.content {
                        ZoneContent::Group { items } => items.first().cloned(),
                        ZoneContent::Folder { path } => Some(path.clone()),
                        ZoneContent::Smart { search } => Some(search.root.clone()),
                        _ => None,
                    }
                }),
                custom_picture: zone.title_icon.is_some(),
                drop_mode: match &zone.content {
                    ZoneContent::Group { .. } => Some(DropMode::Reference),
                    ZoneContent::Folder { .. } if zone.style.portal_copy_drop => {
                        match self.source(zone) {
                            Some(Source::Folder(folder)) => Some(DropMode::Portal {
                                folder,
                                allow_move: zone.style.portal_move_drop,
                            }),
                            _ => None,
                        }
                    }
                    _ => None,
                },
            })
            .collect();
        let selected = tabs.iter().position(|tab| tab.id == active).unwrap_or(0);
        let scroll = self.scroll.get(active).map_or(0, Scroll::pixels);
        let source = self.source(zone);
        let listing = source.as_ref().and_then(|source| self.folders.get(source));
        let portal = if let Some(Source::Folder(path)) = &source {
            let history = self.portals.get(active);
            Some(Portal {
                path: path.clone(),
                back: history.is_some_and(FolderHistory::can_back),
                forward: history.is_some_and(FolderHistory::can_forward),
                up: matches!(&zone.content, ZoneContent::Folder { path: root } if root != path),
            })
        } else {
            None
        };
        let widget = match &zone.content {
            ZoneContent::Note { text } => Some(Widget::Note(text.clone())),
            ZoneContent::Script { .. } => Some(Widget::Script(self.script_text(active))),
            ZoneContent::Clock => {
                let (time, date) = system::clock_text();
                Some(Widget::Clock { time, date })
            }
            _ => None,
        };
        let (mut paths, mut note) = match listing {
            Some(folder) if folder.scanned.is_some() => (
                folder
                    .entries
                    .iter()
                    .filter(|entry| self.interaction.show_hidden_files || !entry.hidden)
                    .map(|entry| entry.path.clone())
                    .collect(),
                folder.note.clone(),
            ),
            _ if source.is_some() => (Vec::new(), Some("Loading files…".into())),
            _ => (Vec::new(), None),
        };
        let hidden_files = listing
            .into_iter()
            .flat_map(|folder| &folder.entries)
            .filter(|entry| entry.hidden)
            .map(|entry| entry.path.clone())
            .collect();
        let query = self.filters.get(active).cloned().unwrap_or_default();
        if !query.is_empty() {
            paths.retain(|path| {
                organize::name_matches(
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                    &query,
                )
            });
            if paths.is_empty() && note.is_none() {
                note = Some("No matching files".into());
            }
        }
        let meta: HashMap<_, _> = if style.item_view == ItemView::Details
            || style.sort.uses_metadata()
            || style.group_by_date
            || style.folders_first
        {
            listing
                .into_iter()
                .flat_map(|listing| &listing.entries)
                .map(|entry| (&entry.path, entry))
                .collect()
        } else {
            HashMap::new()
        };
        let name_key = |path: &PathBuf| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        };
        let sort = if style.group_by_date {
            SortOrder::Date
        } else {
            style.sort
        };
        match sort {
            SortOrder::Manual => {}
            SortOrder::Name => paths.sort_by_cached_key(name_key),
            SortOrder::Type => paths.sort_by_cached_key(|path| {
                (
                    path.extension()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase(),
                    name_key(path),
                )
            }),
            SortOrder::Size => paths.sort_by_cached_key(|path| {
                (
                    std::cmp::Reverse(meta.get(path).map(|entry| entry.bytes)),
                    name_key(path),
                )
            }),
            SortOrder::Date => paths.sort_by_cached_key(|path| {
                (
                    std::cmp::Reverse(meta.get(path).and_then(|entry| entry.newest)),
                    name_key(path),
                )
            }),
        }
        if style.reverse {
            paths.reverse();
        }
        if style.folders_first && !style.group_by_date && sort != SortOrder::Manual {
            paths.sort_by_key(|path| !meta.get(path).is_some_and(|entry| entry.folder));
        }
        let mut sections = Vec::new();
        if style.group_by_date
            && let Some(today) = system::local_file_date(SystemTime::now())
        {
            let mut buckets: Vec<_> = paths
                .into_iter()
                .map(|path| {
                    let bucket = meta
                        .get(&path)
                        .and_then(|entry| entry.newest)
                        .and_then(system::local_file_date)
                        .map_or(DateBucket::Unknown, |date| date.bucket(today));
                    (path, bucket)
                })
                .collect();
            buckets.sort_by(|(_, a), (_, b)| {
                if style.reverse && *a != DateBucket::Unknown && *b != DateBucket::Unknown {
                    b.cmp(a)
                } else {
                    a.cmp(b)
                }
            });
            let mut section = None;
            paths = buckets
                .into_iter()
                .enumerate()
                .map(|(index, (path, bucket))| {
                    if section != Some(bucket) {
                        sections.push(ItemSection {
                            start: index,
                            label: bucket.label(),
                        });
                        section = Some(bucket);
                    }
                    path
                })
                .collect();
        }
        let details = if style.item_view == ItemView::Details {
            paths
                .iter()
                .map(|path| system::describe_file(path, meta.get(path).copied()))
                .collect()
        } else {
            Vec::new()
        };
        let appearance = self.layout.appearance();
        let show_names = style.show_names.unwrap_or(!appearance.hide_file_names);
        let mut look = self.look.clone();
        if let Some(size) = style.text_percent {
            look.text_percent = size.clamp(80, 175);
        }
        if let Some(font) = zone.font.as_ref().filter(|font| !font.trim().is_empty()) {
            look.font.clone_from(font);
        }
        if tabs.len() > 1 {
            for id in ids.iter().filter(|id| id.as_str() != active) {
                if let Some(Zone {
                    content: ZoneContent::Group { items },
                    style,
                    ..
                }) = self.layout.zone(id)
                {
                    let logical_size = if style.item_view == ItemView::List {
                        18
                    } else if look.compact_items {
                        32
                    } else {
                        38
                    };
                    for path in items.iter().take(6) {
                        icons::preload(path, px(logical_size, panel.dpi), false);
                    }
                }
            }
        }
        let panel = &self.panels[index];
        let scroll = ScrollFrame {
            offset: scroll,
            visible: window::scene(panel.hwnd).is_some_and(|scene| scene.scroll.get().visible),
        };
        let selection = self
            .selections
            .entry(tabs[selected].id.clone())
            .or_default()
            .clone();
        let focused =
            window::scene(panel.hwnd).is_some_and(|previous| previous.selection.borrow().active);
        selection.borrow_mut().active = focused;
        let mut scene = Scene {
            tabs,
            active: selected,
            paths,
            scroll: std::cell::Cell::new(scroll),
            selection,
            folder: !matches!(zone.content, ZoneContent::Group { .. }),
            portal,
            widget,
            query,
            details,
            hidden_files,
            sections,
            locked: self.layout.zone(&panel.id).is_some_and(|zone| zone.locked),
            fence_selected: self.selected_fences.contains(&panel.id),
            note,
            style,
            look,
            backdrop: panel.has_backdrop,
            glass: panel.has_backdrop
                && panel
                    .backdrop
                    .as_ref()
                    .is_some_and(|surface| surface.liquid()),
            layered: panel.layered,
            title_opacity: appearance.title_opacity,
            show_names,
            full: (panel.roll_edge().is_some()
                && !self
                    .drag
                    .as_ref()
                    .is_some_and(|drag| drag.hwnd == panel.hwnd && drag.resize))
            .then_some(panel.full),
            compact: panel.compact(),
            title_hot: panel.title_hot,
            can_pin: panel.foldable_edge().is_some(),
            dpi: panel.dpi,
        };
        let previous_auto = window::scene(panel.hwnd).is_some_and(|old| old.style.auto_height);
        let manual = self.layout.zone(&panel.id).expect("panel owner").bounds;
        let panel = &mut self.panels[index];
        let dragging = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.includes(panel.hwnd));
        if !dragging
            && ((style.auto_height && scene.widget.is_none())
                || (previous_auto && !style.auto_height))
        {
            let area = system::work_for(panel.full);
            let desired = if style.auto_height {
                Bounds {
                    height: scene.fit_height(panel.full.width),
                    ..panel.full
                }
            } else {
                Bounds {
                    height: manual.height,
                    ..panel.full
                }
            };
            let full = place_zone(desired, panel.edge, area, panel.dpi);
            if panel.full != full {
                panel.full = full;
                panel.shown = tween(panel.strip(), full, panel.progress);
                scene.full = panel.roll_edge().is_some().then_some(full);
                panel.place();
            }
        }
        window::show_scene(panel.hwnd, scene);
    }

    fn command(&mut self, command: Command) -> Result<(), String> {
        match command {
            Command::Open if self.layout.zones.is_empty() => {
                self.new_fence(cursor(), None, None, true)
            }
            Command::Open => Ok(()),
            Command::Create(point) => self.new_fence(point, None, None, false),
            Command::Draw => self.start_drawing(false),
            Command::Settings => self.action(self.control, Action::Settings),
            Command::Peek => self.peek(),
            Command::ToggleHidden => {
                self.set_hidden(!self.hidden);
                Ok(())
            }
            Command::DesktopClick => {
                self.clear_fence_selection();
                if self.layout.appearance().desktop_double_click {
                    self.set_hidden(!self.hidden);
                }
                Ok(())
            }
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::Hide | Command::Show => {
                self.set_hidden(matches!(command, Command::Hide));
                Ok(())
            }
            Command::SelectFences => self.start_drawing(true),
            Command::Quit => self.action(self.control, Action::Quit),
            Command::PrepareUninstall => {
                self.exit_pending = true;
                Ok(())
            }
        }
    }

    fn new_fence(
        &mut self,
        point: POINT,
        drawn: Option<Bounds>,
        folder: Option<PathBuf>,
        centered: bool,
    ) -> Result<(), String> {
        let title = folder
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let content = folder.map_or_else(
            || ZoneContent::Group { items: Vec::new() },
            |path| ZoneContent::Folder { path },
        );
        self.new_zone(point, drawn, content, title, centered)
    }

    fn new_zone(
        &mut self,
        point: POINT,
        drawn: Option<Bounds>,
        content: ZoneContent,
        title: Option<String>,
        centered: bool,
    ) -> Result<(), String> {
        if self.hidden {
            self.set_hidden(false);
        }
        let id = self.next_fence_id();
        let area = system::work_at(point);
        let bounds = drawn.unwrap_or(Bounds {
            x: if centered {
                area.x + (area.width / 2) as i32 - 170
            } else {
                point.x
            },
            y: if centered {
                area.y + (area.height / 2) as i32 - 110
            } else {
                point.y
            },
            width: 340,
            height: 220,
        });
        let title = title.unwrap_or_else(|| format!("Fence {}", self.next_id));
        let bounds = place_zone(bounds, None, area, 96);
        let snapping = self
            .layout
            .appearance
            .as_ref()
            .map_or_else(Default::default, |a| a.snapping);
        let dock = if !centered && snapping.monitor_edges {
            bounds.snapped(
                area,
                px(snapping.distance.clamp(1, 48), system::dpi_at(point)),
            )
        } else {
            None
        };
        let desired = dock.map_or(bounds, |edge| edge.anchor(bounds, area));
        let (bounds, dock) = self
            .clear_placement(desired, dock, area, system::dpi_at(point), None)
            .ok_or(
                "There is no room for this fence. Allow overlaps or make space on the display.",
            )?;
        self.append_zone(id.clone(), title, bounds, dock, content);
        if let Err(error) = self.add_panel(&id) {
            self.layout.remove(&id);
            return Err(error);
        }
        self.anchor();
        self.refresh_folders();
        self.save()
    }

    fn append_zone(
        &mut self,
        id: String,
        title: String,
        bounds: Bounds,
        dock: Option<Edge>,
        content: ZoneContent,
    ) {
        self.layout.zones.push(Zone {
            id,
            title,
            bounds,
            dock,
            rolled: false,
            dock_open: false,
            locked: false,
            desktop: None,
            keep_visible: false,
            font: None,
            content,
            title_icon: None,
            style: Style::default(),
        });
        self.next_id += 1;
    }

    fn next_fence_id(&mut self) -> String {
        while self
            .layout
            .zone(&format!("fence-{}", self.next_id))
            .is_some()
        {
            self.next_id += 1;
        }
        format!("fence-{}", self.next_id)
    }

    fn start_drawing(&mut self, select: bool) -> Result<(), String> {
        if self.drawing.is_some() {
            return Ok(());
        }
        let area = system::virtual_screen();
        window::DRAW_BOX.set(None);
        let hwnd = window::overlay(area).map_err(|error| error.to_string())?;
        self.drawing = Some(Drawing {
            hwnd,
            area,
            start: None,
            select,
        });
        Ok(())
    }

    fn end_drawing(&mut self, finish: Option<POINT>) -> Result<(), String> {
        let Some(drawing) = self.drawing.take() else {
            return Ok(());
        };
        window::release(drawing.hwnd);
        window::destroy(drawing.hwnd, false);
        window::DRAW_BOX.set(None);
        if let Some((start, end)) = drawing.start.zip(finish) {
            let area = rectangle(start, end);
            if drawing.select {
                self.select_fences(Bounds {
                    x: area.x + drawing.area.x,
                    y: area.y + drawing.area.y,
                    ..area
                });
                return Ok(());
            }
            if area.width >= 24 && area.height >= 24 {
                let screen = POINT {
                    x: start.x + drawing.area.x,
                    y: start.y + drawing.area.y,
                };
                return self.new_fence(
                    screen,
                    Some(Bounds {
                        x: area.x + drawing.area.x,
                        y: area.y + drawing.area.y,
                        ..area
                    }),
                    None,
                    false,
                );
            }
        }
        Ok(())
    }

    fn handle(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Command(command) => self.command(command)?,
            Event::Tick if !self.frame_pending => self.tick()?,
            Event::Frame => {
                self.frame_pending = false;
                self.tick()?;
            }
            Event::TrayRestart => window::tray(self.control, true),
            Event::Tray => {
                self.tooltip.reset();
                let mut rows = vec![
                    Row::item("Create fence", Mark::Add, Action::Create),
                    Row::item("Draw fence…", Mark::Draw, Action::Draw),
                    Row::item("Select fences by area…", Mark::Draw, Action::SelectFences),
                    Row::item(
                        "Create folder fence…",
                        Mark::Icon(Icon::Folder),
                        Action::NewFolder,
                    ),
                    Self::smart_menu(),
                    Row::group(
                        "Organize files…",
                        Mark::Stack,
                        vec![
                            Row::item(
                                "Organize desktop files",
                                Mark::Icon(Icon::Folder),
                                Action::OrganizeDesktop,
                            ),
                            Row::item("Choose a folder…", Mark::Open, Action::OrganizeFolder),
                        ],
                    ),
                    Row::item("Manage sorting rules…", Mark::Sort, Action::ManageRules),
                    Row::choice(
                        "Show empty fences",
                        Mark::Open,
                        self.reveal_empty,
                        Action::ToggleEmptyFences,
                    ),
                    Row::item("Create note…", Mark::Edit, Action::NewNote),
                    Row::item("Create clock", Mark::Add, Action::NewClock),
                    Row::item("Create script fence…", Mark::Add, Action::NewScript),
                    Row::Separator,
                    Row::item("Peek and search…", Mark::Open, Action::Peek),
                    Row::item(
                        if self.hidden {
                            "Show fences"
                        } else {
                            "Hide fences"
                        },
                        Mark::Icon(Icon::Grid),
                        Action::ToggleHidden,
                    ),
                    Row::group(
                        "Layout snapshots",
                        Mark::Stack,
                        vec![
                            Row::item("Save snapshot…", Mark::Add, Action::SaveSnapshot),
                            Row::item("Restore snapshot…", Mark::Reset, Action::RestoreSnapshot),
                            Row::Separator,
                            Row::item("Import configuration…", Mark::Open, Action::Import),
                            Row::item("Export configuration…", Mark::Open, Action::Export),
                        ],
                    ),
                    Row::group(
                        "Display profiles",
                        Mark::Stack,
                        vec![
                            Row::item(
                                "Save layout for connected displays",
                                Mark::Add,
                                Action::SaveDisplayProfile,
                            ),
                            Row::item(
                                "Restore layout for connected displays",
                                Mark::Reset,
                                Action::RestoreDisplayProfile,
                            ),
                        ],
                    ),
                ];
                if let Some(displays) = Self::display_menu() {
                    rows.push(displays);
                }
                if !self.undo.is_empty() {
                    rows.push(Row::item("Undo", Mark::Reset, Action::Undo));
                }
                if !self.redo.is_empty() {
                    rows.push(Row::item("Redo", Mark::Reset, Action::Redo));
                }
                rows.extend([
                    Row::Separator,
                    Row::item("Settings…", Mark::Settings, Action::Settings),
                    Row::item("Exit RustyFences", Mark::Close, Action::Quit),
                ]);
                if let Some(action) = self.menu(self.control, cursor(), rows) {
                    self.action(self.control, action)?;
                }
            }
            Event::Close(hwnd) if hwnd == self.control => self.action(hwnd, Action::Quit)?,
            Event::Close(hwnd) | Event::Cancel(hwnd)
                if self
                    .drawing
                    .as_ref()
                    .is_some_and(|drawing| drawing.hwnd == hwnd) =>
            {
                self.end_drawing(None)?
            }
            Event::Press(hwnd, point)
                if self
                    .drawing
                    .as_ref()
                    .is_some_and(|drawing| drawing.hwnd == hwnd) =>
            {
                if let Some(drawing) = &mut self.drawing {
                    drawing.start = Some(point);
                }
                window::capture(hwnd);
            }
            Event::Move(hwnd, point)
                if self
                    .drawing
                    .as_ref()
                    .is_some_and(|drawing| drawing.hwnd == hwnd) =>
            {
                if let Some(start) = self.drawing.as_ref().and_then(|drawing| drawing.start) {
                    window::DRAW_BOX.set(Some(rectangle(start, point)));
                    window::repaint(hwnd);
                }
            }
            Event::Release(hwnd, point)
                if self
                    .drawing
                    .as_ref()
                    .is_some_and(|drawing| drawing.hwnd == hwnd) =>
            {
                self.end_drawing(Some(point))?
            }
            Event::Context(hwnd, _)
                if self
                    .drawing
                    .as_ref()
                    .is_some_and(|drawing| drawing.hwnd == hwnd) =>
            {
                self.end_drawing(None)?
            }
            Event::ItemPress(hwnd, point, _)
                if self
                    .drawing
                    .as_ref()
                    .is_some_and(|drawing| drawing.hwnd == hwnd) =>
            {
                self.handle(Event::Press(hwnd, point))?;
            }
            Event::Press(hwnd, point) => self.press(hwnd, point),
            Event::ItemPress(hwnd, point, modifiers) => {
                self.press_with_modifiers(hwnd, point, modifiers)
            }
            Event::Move(hwnd, point)
                if self.marquee.as_ref().is_some_and(|band| band.hwnd == hwnd) =>
            {
                self.move_marquee(hwnd, point);
            }
            Event::Release(hwnd, point)
                if self.marquee.as_ref().is_some_and(|band| band.hwnd == hwnd) =>
            {
                self.move_marquee(hwnd, point);
                self.end_marquee(hwnd);
            }
            Event::Move(hwnd, point)
                if self
                    .scroll_drag
                    .as_ref()
                    .is_some_and(|drag| drag.hwnd == hwnd) =>
            {
                self.drag_scrollbar(hwnd, point.y);
            }
            Event::Release(hwnd, point)
                if self
                    .scroll_drag
                    .as_ref()
                    .is_some_and(|drag| drag.hwnd == hwnd) =>
            {
                self.drag_scrollbar(hwnd, point.y);
                self.scroll_drag = None;
                window::release(hwnd);
            }
            Event::Move(hwnd, _) if self.drag.as_ref().is_some_and(|drag| drag.hwnd == hwnd) => {
                self.drag_to(cursor())
            }
            Event::Move(hwnd, point)
                if self
                    .reference_drag
                    .as_ref()
                    .is_some_and(|drag| drag.hwnd == hwnd) =>
            {
                self.drag_references(hwnd, point)?;
            }
            Event::Release(hwnd, _) if self.drag.as_ref().is_some_and(|drag| drag.hwnd == hwnd) => {
                let point = cursor();
                self.drag_to(point);
                self.finish_drag(point, true)?;
            }
            Event::Release(hwnd, point)
                if self
                    .reference_drag
                    .as_ref()
                    .is_some_and(|drag| drag.hwnd == hwnd) =>
            {
                self.release_reference(point)?;
            }
            Event::Release(hwnd, point) => self.click(hwnd, point)?,
            Event::Cancel(hwnd) if self.marquee.as_ref().is_some_and(|band| band.hwnd == hwnd) => {
                self.end_marquee(hwnd)
            }
            Event::Cancel(hwnd)
                if self
                    .scroll_drag
                    .as_ref()
                    .is_some_and(|drag| drag.hwnd == hwnd) =>
            {
                self.scroll_drag = None;
                window::release(hwnd);
            }
            Event::Cancel(hwnd) if self.drag.as_ref().is_some_and(|drag| drag.hwnd == hwnd) => {
                self.drag_end(false)?
            }
            Event::Cancel(hwnd)
                if self
                    .reference_drag
                    .as_ref()
                    .is_some_and(|drag| drag.hwnd == hwnd) =>
            {
                self.reference_drag = None;
                window::release(hwnd);
            }
            Event::Double(hwnd, point) => {
                if let Some((hit, scene)) = self.hit(hwnd, point) {
                    match hit {
                        Hit::Item(item) if !self.interaction.single_click_files => {
                            self.action(hwnd, Action::Open(scene.paths[item].clone()))?
                        }
                        Hit::Title | Hit::Tab(_) if self.interaction.double_click_roll => {
                            self.action(hwnd, Action::Roll)?;
                        }
                        Hit::Resize => self.action(hwnd, Action::Fit)?,
                        Hit::Note(_) | Hit::Body
                            if matches!(scene.widget, Some(Widget::Note(_))) =>
                        {
                            self.action(hwnd, Action::EditNote)?
                        }
                        Hit::Body if scene.portal.as_ref().is_some_and(|portal| portal.up) => {
                            self.action(hwnd, Action::Navigate(Navigate::Up))?;
                        }
                        _ => {}
                    }
                }
            }
            Event::Context(hwnd, point) => {
                self.tooltip.reset();
                self.context(hwnd, point)?;
                self.anchor();
            }
            Event::FinishName(popup, commit)
                if self
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.popup == popup) =>
            {
                let editor = self.editor.take().expect("active title editor");
                let index = self.index(editor.owner);
                let title = commit
                    .then(|| editor.text())
                    .filter(|title| !title.is_empty());
                if let Some(title) = title
                    && let Some(zone) = self.layout.zone_mut(&editor.tab)
                    && title != zone.title
                {
                    zone.title = title;
                    if let Some(index) = index {
                        self.draw(index);
                    }
                    self.save()?;
                }
            }
            Event::Drop(hwnd, target, paths) => {
                if let Some(index) = self.index(hwnd) {
                    let id =
                        target.unwrap_or_else(|| self.active(&self.panels[index].id).to_owned());
                    if let Some(Zone {
                        content: ZoneContent::Group { items },
                        ..
                    }) = self.layout.zone_mut(&id)
                    {
                        paths::extend_references(items, paths);
                        self.update_assignments();
                        self.refresh_folders();
                        self.draw(index);
                        self.sync_visibility();
                        self.save()?;
                    }
                }
            }
            Event::MoveDrop(source, target, paths) => {
                if let Some(hwnd) = self
                    .panels
                    .iter()
                    .find(|panel| self.active(&panel.id) == source)
                    .map(|panel| panel.hwnd)
                {
                    self.action(hwnd, Action::MoveReferences { paths, target })?;
                }
            }
            Event::PortalDrop {
                id,
                folder,
                items,
                operation,
            } => {
                self.portal_operation(&id, folder, items, operation)?;
            }
            Event::Key(hwnd, key) => {
                self.tooltip.reset();
                self.key(hwnd, key)?;
            }
            Event::Character(hwnd, unit) => self.type_filter(hwnd, unit),
            Event::Focus(hwnd, active) => {
                if let Some(scene) = window::scene(hwnd) {
                    let mut selection = scene.selection.borrow_mut();
                    if selection.active != active {
                        selection.active = active;
                        selection.changed();
                        window::repaint(hwnd);
                    }
                }
            }
            Event::Zoom(hwnd, delta) => self.zoom(hwnd, delta)?,
            Event::Wheel(hwnd, delta) => {
                self.tooltip.reset();
                self.scroll_wheel(hwnd, delta);
            }
            Event::Refresh => self.refresh_display(),
            Event::GlassPaintFailed(hwnd) => {
                if let Some(index) = self.index(hwnd) {
                    self.panels[index].use_gdi();
                    self.draw(index);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn hit(&self, hwnd: HWND, point: POINT) -> Option<(Hit, Rc<Scene>)> {
        let scene = window::scene(hwnd)?;
        Some((scene.hit(view::client(hwnd), point.x, point.y), scene))
    }

    fn press(&mut self, hwnd: HWND, point: POINT) {
        self.press_with_modifiers(hwnd, point, Modifiers::default());
    }

    fn press_with_modifiers(&mut self, hwnd: HWND, point: POINT, modifiers: Modifiers) {
        self.tooltip.reset();
        let Some(index) = self.index(hwnd) else {
            return;
        };
        let Some((hit, scene)) = self.hit(hwnd, point) else {
            return;
        };
        window::focus(hwnd);
        self.header_press = matches!(hit, Hit::Sort | Hit::Roll | Hit::Tabs).then_some((hwnd, hit));
        if matches!(hit, Hit::Title | Hit::Tab(_)) && modifiers.ctrl {
            let id = self.panels[index].id.clone();
            if !self.selected_fences.remove(&id) {
                self.selected_fences.insert(id);
            }
            self.draw(index);
            return;
        }
        let moving_selection = self.selected_fences.contains(&self.panels[index].id)
            && matches!(hit, Hit::Title | Hit::Tab(_))
            && self.selected_fences.len() > 1;
        if !moving_selection && !self.selected_fences.is_empty() {
            self.clear_fence_selection();
        }
        if matches!(hit, Hit::Scrollbar)
            && let Some(bar) = scene.scrollbar(view::client(hwnd))
        {
            let on_thumb = bar.thumb.contains(point.x, point.y);
            let grab = if on_thumb {
                point.y - bar.thumb.y
            } else {
                bar.thumb.height as i32 / 2
            };
            self.scroll_drag = Some(ScrollDrag {
                hwnd,
                grab,
                last_y: on_thumb.then_some(point.y),
            });
            window::capture(hwnd);
            if !on_thumb {
                self.drag_scrollbar(hwnd, point.y);
            }
            return;
        }
        if let Hit::Item(item) = hit {
            let release = scene
                .selection
                .borrow_mut()
                .press(&scene.paths, item, modifiers);
            window::repaint(hwnd);
            self.reference_drag = Some(ReferenceDrag {
                hwnd,
                start: point,
                id: scene.tabs[scene.active].id.clone(),
                path: scene.paths[item].clone(),
                release,
                open_on_release: self.interaction.single_click_files
                    && !modifiers.ctrl
                    && !modifiers.shift,
                tried_ole: false,
            });
            window::capture(hwnd);
            return;
        }
        if matches!(hit, Hit::Body)
            && scene.widget.is_none()
            && scene
                .viewport(view::client(hwnd))
                .contains(point.x, point.y)
        {
            let mut selection = scene.selection.borrow_mut();
            if !modifiers.ctrl && !modifiers.shift {
                selection.clear();
                window::repaint(hwnd);
            }
            if self.interaction.marquee_selection {
                self.marquee = Some(Marquee {
                    hwnd,
                    start: point,
                    base: selection.files.clone(),
                    modifiers,
                });
                window::capture(hwnd);
            }
            return;
        }
        if !scene.locked && matches!(hit, Hit::Title | Hit::Resize | Hit::Tab(_)) {
            let companions = if moving_selection {
                self.panels
                    .iter()
                    .filter(|panel| {
                        panel.hwnd != hwnd
                            && self.selected_fences.contains(&panel.id)
                            && self.is_visible(&panel.id)
                            && self.layout.zone(&panel.id).is_some_and(|zone| !zone.locked)
                    })
                    .map(|panel| (panel.hwnd, panel.full))
                    .collect()
            } else {
                Vec::new()
            };
            let tab = match hit {
                Hit::Tab(index) if companions.is_empty() => Some(scene.tabs[index].id.clone()),
                _ => None,
            };
            self.drag = Some(Drag {
                hwnd,
                start: cursor(),
                base: self.panels[index].full,
                resize: matches!(hit, Hit::Resize),
                tab,
                moved: false,
                companions,
            });
            window::capture(hwnd);
        }
    }

    fn release_reference(&mut self, released: POINT) -> Result<(), String> {
        let Some(drag) = self.reference_drag.take() else {
            return Ok(());
        };
        window::release(drag.hwnd);
        let Some(scene) =
            window::scene(drag.hwnd).filter(|scene| scene.tabs[scene.active].id == drag.id)
        else {
            return Ok(());
        };
        if released
            .x
            .abs_diff(drag.start.x)
            .max(released.y.abs_diff(drag.start.y))
            < 5
        {
            if let Some((Hit::Item(index), _)) = self.hit(drag.hwnd, released)
                && scene.paths[index] == drag.path
            {
                scene
                    .selection
                    .borrow_mut()
                    .release(&drag.path, drag.release);
                window::repaint(drag.hwnd);
                if drag.open_on_release {
                    return self.action(drag.hwnd, Action::Open(drag.path));
                }
            }
            return Ok(());
        }
        if scene.folder {
            return Ok(());
        }
        let point = window::screen(drag.hwnd, released);
        let target = self
            .panels
            .iter()
            .rev()
            .filter(|panel| self.on_desktop(&panel.id))
            .find_map(|panel| {
                if !panel.shown.contains(point.x, point.y) {
                    return None;
                }
                let p = window::local(panel.hwnd, point);
                let scene = window::scene(panel.hwnd)?;
                let (id, mode) = scene.drop_tab(view::client(panel.hwnd), p.x, p.y)?;
                if !matches!(mode, DropMode::Reference) {
                    return None;
                }
                (id != drag.id).then(|| id.to_owned())
            });
        if let Some(target) = target {
            self.action(
                drag.hwnd,
                Action::MoveReferences {
                    paths: scene.selected_paths(),
                    target,
                },
            )?;
        }
        Ok(())
    }

    fn drag_references(&mut self, hwnd: HWND, point: POINT) -> Result<(), String> {
        let Some(drag) = &mut self.reference_drag else {
            return Ok(());
        };
        if drag.tried_ole
            || point
                .x
                .abs_diff(drag.start.x)
                .max(point.y.abs_diff(drag.start.y))
                < 5
        {
            return Ok(());
        }
        drag.tried_ole = true;
        let Some(scene) =
            window::scene(hwnd).filter(|scene| scene.tabs[scene.active].id == drag.id)
        else {
            return Ok(());
        };
        let paths = scene.selected_paths();
        if let Some(data) = window::shell_file_data(&paths).ok().flatten() {
            let origin = (!scene.folder).then(|| drag.id.clone());
            self.reference_drag = None;
            window::release(hwnd);
            window::drag_files(&data, origin).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn click(&mut self, hwnd: HWND, point: POINT) -> Result<(), String> {
        let header_press = self.header_press.take();
        let Some((hit, scene)) = self.hit(hwnd, point) else {
            return Ok(());
        };
        let header_click = header_press == Some((hwnd, hit));
        match hit {
            Hit::Sort if header_click => {
                if let Some(action) = self.menu(hwnd, cursor(), Self::sort_rows(scene.style)) {
                    self.action(hwnd, action)?;
                }
                self.anchor();
            }
            Hit::Roll if header_click => self.action(hwnd, Action::Roll)?,
            Hit::Tabs if header_click => {
                let choices = scene
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(index, tab)| {
                        Row::choice(
                            tab.title.clone(),
                            Mark::Icon(tab.icon),
                            index == scene.active,
                            Action::Tab(tab.id.clone()),
                        )
                    })
                    .collect();
                if let Some(action) = self.menu(hwnd, cursor(), choices) {
                    self.action(hwnd, action)?;
                }
                self.anchor();
            }
            Hit::Back => self.action(hwnd, Action::Navigate(Navigate::Back))?,
            Hit::Forward => self.action(hwnd, Action::Navigate(Navigate::Forward))?,
            Hit::Up => self.action(hwnd, Action::Navigate(Navigate::Up))?,
            Hit::Note(line) => {
                if let Some(index) = self.index(hwnd) {
                    self.toggle_note_line(index, line)?;
                }
            }
            Hit::Tab(tab) if scene.locked => {
                self.action(hwnd, Action::Tab(scene.tabs[tab].id.clone()))?
            }
            _ => {}
        }
        Ok(())
    }

    fn drag_to(&mut self, point: POINT) {
        let Some(drag) = &mut self.drag else { return };
        let (dx, dy) = (point.x - drag.start.x, point.y - drag.start.y);
        if !drag.moved && dx.abs().max(dy.abs()) < 4 {
            return;
        }
        drag.moved = true;
        let (dragged, resize) = (drag.hwnd, drag.resize);
        if drag.tab.is_some() {
            return;
        }
        if !drag.companions.is_empty() {
            let members: Vec<_> = std::iter::once((drag.hwnd, drag.base))
                .chain(drag.companions.iter().copied())
                .collect();
            self.move_fence_selection(&members, dx, dy, point);
            return;
        }
        let index = self
            .panels
            .iter()
            .position(|panel| panel.hwnd == dragged)
            .expect("dragged panel");
        let panel = &self.panels[index];
        let mut next = drag.base;
        if resize {
            next.width = next
                .width
                .saturating_add_signed(dx)
                .max(px(MIN_WIDTH, panel.dpi));
            next.height = next
                .height
                .saturating_add_signed(dy)
                .max(px(MIN_HEIGHT, panel.dpi));
        } else {
            next.x += dx;
            next.y += dy;
        }
        if !features::override_snap() {
            let snapping = self
                .layout
                .appearance
                .as_ref()
                .map_or_else(Default::default, |a| a.snapping);
            let threshold = px(snapping.distance.clamp(1, 48), panel.dpi);
            let area = system::work_for(next);
            if snapping.resize_cells
                && resize
                && let Some(scene) = window::scene(panel.hwnd)
            {
                next = scene.snap_to_cells(next);
            }
            if snapping.other_fences {
                next = rustyfences::placement::snap_neighbors(
                    next,
                    self.panels
                        .iter()
                        .filter(|other| other.hwnd != dragged && self.is_visible(&other.id))
                        .map(|other| other.shown),
                    threshold,
                    px(snapping.gap.min(32), panel.dpi) as i32,
                    resize,
                );
            }
            if snapping.center_lines && !resize {
                next = next.snap_center(area, threshold);
            }
            if snapping.monitor_edges {
                next = next.snap_work_area(area, threshold, resize);
            }
            next.width = next.width.max(px(MIN_WIDTH, panel.dpi));
            next.height = next.height.max(px(MIN_HEIGHT, panel.dpi));
        }
        let snapping = self.layout.appearance().snapping;
        if snapping.guide_lines {
            let area = system::work_for(next);
            let guides = rustyfences::placement::alignment_lines(
                next,
                area,
                self.panels
                    .iter()
                    .filter(|other| other.hwnd != dragged && self.is_visible(&other.id))
                    .map(|other| other.shown),
                px(snapping.gap.min(32), self.panels[index].dpi),
            );
            self.guides.show(guides, self.look.accent());
        }
        let panel = &mut self.panels[index];
        if panel.shown == next && panel.open && panel.edge.is_none() {
            return;
        }
        panel.open = true;
        panel.progress = 1.;
        let reset_canvas = window::scene(panel.hwnd)
            .is_some_and(|scene| scene.compact.is_some() || resize && scene.full.is_some());
        panel.edge = None;
        panel.full = next;
        panel.shown = next;
        panel.place();
        if reset_canvas {
            self.draw(index);
        } else if resize {
            window::repaint(panel.hwnd);
        }
    }

    fn drag_end(&mut self, commit: bool) -> Result<(), String> {
        self.finish_drag(cursor(), commit)
    }

    fn finish_drag(&mut self, point: POINT, commit: bool) -> Result<(), String> {
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        self.guides.hide();
        window::release(drag.hwnd);
        if !drag.companions.is_empty() && drag.moved {
            return self.finish_fence_selection(drag, commit);
        }
        if let Some(tab) = drag.tab {
            if commit && !drag.moved {
                self.action(drag.hwnd, Action::Tab(tab))?;
            } else if commit && !drag.base.contains(point.x, point.y) {
                if let Some((target, slot)) = self.drop_target(drag.hwnd, point) {
                    self.layout.detach(&tab);
                    self.layout.merge_at(&tab, &target, slot);
                    self.reconcile()?;
                    self.save()?;
                } else {
                    self.detach_tab_at(&tab, point)?;
                }
            } else if commit
                && point.y < drag.base.y + px(HEADER, dpi(drag.hwnd)) as i32
                && let Some(scene) = window::scene(drag.hwnd)
            {
                let slot = scene.insertion_slot(drag.base.width, point.x - drag.base.x);
                self.layout.reorder_tab(&tab, slot);
                if let Some(index) = self.index(drag.hwnd) {
                    self.draw(index);
                }
                self.save()?;
            }
            self.anchor();
            return Ok(());
        }
        if !drag.moved {
            self.anchor();
            return Ok(());
        }
        let Some(index) = self.index(drag.hwnd) else {
            return Ok(());
        };
        let id = self.panels[index].id.clone();
        if !commit {
            let zone = self.layout.zone(&id).expect("panel owner");
            let panel = &mut self.panels[index];
            panel.full = drag.base;
            panel.edge = zone.dock;
            panel.open = true;
            panel.shown = panel.full;
            panel.place();
            self.draw(index);
            self.anchor();
            return Ok(());
        }
        let target = self.drop_target(drag.hwnd, point);
        if commit
            && !drag.resize
            && let Some((target, slot)) = target
        {
            self.layout.merge_at(&id, &target, slot);
            self.reconcile()?;
        } else {
            let panel = &self.panels[index];
            let area = if drag.resize {
                system::work_for(drag.base)
            } else {
                system::work_at(point)
            };
            let fitted = place_zone(panel.full, None, area, panel.dpi);
            let snapping = self
                .layout
                .appearance
                .as_ref()
                .map_or_else(Default::default, |a| a.snapping);
            let edge = (snapping.monitor_edges && !features::override_snap())
                .then(|| fitted.snapped(area, px(snapping.distance.clamp(1, 48), panel.dpi)))
                .flatten();
            let desired = edge.map_or(fitted, |edge| edge.anchor(fitted, area));
            let clearance = self.clear_placement(desired, edge, area, panel.dpi, Some(drag.hwnd));
            let (full, edge) = clearance
                .unwrap_or_else(|| (drag.base, self.layout.zone(&id).expect("panel owner").dock));
            let panel = &mut self.panels[index];
            panel.full = full;
            panel.edge = edge;
            panel.armed = false;
            panel.hover_started = None;
            panel.hover_lost = None;
            let zone = self.layout.zone_mut(&id).expect("panel owner");
            zone.bounds = panel.full;
            if zone.dock != edge {
                zone.dock_open = false;
                panel.dock_open = false;
            }
            zone.dock = edge;
            panel.open = panel.foldable_edge().is_none();
            self.draw(index);
            self.anchor();
        }
        self.save()
    }

    fn clear_placement(
        &self,
        desired: Bounds,
        edge: Option<Edge>,
        area: Bounds,
        dpi: u32,
        ignored: Option<HWND>,
    ) -> Option<(Bounds, Option<Edge>)> {
        let settings = self.layout.appearance().snapping;
        if settings.allow_overlap {
            return Some((desired, edge));
        }
        let neighbors: Vec<_> = self
            .panels
            .iter()
            .filter(|panel| {
                Some(panel.hwnd) != ignored
                    && self.is_visible(&panel.id)
                    && panel.shown.overlaps(area, 0)
            })
            .map(|panel| panel.shown)
            .collect();
        let bounds = rustyfences::placement::nearest_open(
            desired,
            area,
            &neighbors,
            px(settings.gap.min(32), dpi),
        )?;
        Some((
            bounds,
            edge.filter(|edge| edge.anchor(bounds, area) == bounds),
        ))
    }

    fn drop_target(&self, dragged: HWND, point: POINT) -> Option<(String, usize)> {
        let panel = self
            .panels
            .iter()
            .rev()
            .filter(|panel| panel.hwnd != dragged && self.is_visible(&panel.id))
            .find(|panel| {
                let title = panel.compact().map_or_else(
                    || Bounds {
                        height: panel.shown.height.min(px(HEADER, panel.dpi)),
                        ..panel.shown
                    },
                    |_| panel.strip(),
                );
                title.contains(point.x, point.y)
            })?;
        let scene = window::scene(panel.hwnd)?;
        Some((
            panel.id.clone(),
            scene.insertion_slot(panel.shown.width, point.x - panel.shown.x),
        ))
    }

    fn detach_tab_at(&mut self, tab: &str, point: POINT) -> Result<(), String> {
        let Some(stack) = self.layout.stack(tab) else {
            return Ok(());
        };
        let owner = self.layout.zone(stack.owner()).expect("tab stack owner");
        let former = owner.bounds;
        let dock = owner.dock;
        let was_owner = owner.id == tab;
        let remaining = stack.tabs.iter().find(|id| id.as_str() != tab).cloned();
        self.layout.detach(tab);
        let area = system::work_at(point);
        let zone = self.layout.zone_mut(tab).expect("detached tab");
        zone.bounds = Bounds {
            x: point.x.saturating_sub(30),
            y: point.y.saturating_sub(12),
            ..former
        }
        .fitted(area);
        zone.dock = None;
        if was_owner && let Some(remaining) = remaining {
            let zone = self.layout.zone_mut(&remaining).expect("remaining tab");
            zone.bounds = former;
            zone.dock = dock;
            // Recreate this panel at the detached tab's new location.
            if let Some(index) = self.panels.iter().position(|panel| panel.id == tab) {
                let mut panel = self.panels.remove(index);
                panel.backdrop = None;
                window::destroy(panel.hwnd, true);
            }
        }
        self.reconcile()?;
        self.save()
    }

    fn context(&mut self, hwnd: HWND, point: POINT) -> Result<(), String> {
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
                vec![
                    Row::item("Choose color…", Mark::Color, Action::Color),
                    Row::item("Use RustyFiles accent", Mark::Reset, Action::ResetColor),
                ],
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

    fn sort_rows(style: Style) -> Vec<Row<Action>> {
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

    fn smart_menu() -> Row<Action> {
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

    fn menu<T>(&self, owner: HWND, point: POINT, rows: Vec<Row<T>>) -> Option<T> {
        interface::menu(
            owner,
            rows,
            &self.look,
            point,
            self.look.material(Material::Host) == Material::LiquidGlass,
        )
    }

    fn action(&mut self, hwnd: HWND, action: Action) -> Result<(), String> {
        match action {
            Action::ItemProperties(path) => return system::file_properties(hwnd, &path),
            Action::ShellMenu(paths) => return shell_menu::open(hwnd, cursor(), &paths),
            Action::RenameItem(path) => return self.rename_item(path),
            Action::RecycleItems(items) => {
                if let Some(scene) = window::scene(hwnd)
                    && let Some(portal) = &scene.portal
                {
                    let id = &scene.tabs[scene.active].id;
                    return self.portal_operation(
                        id,
                        portal.path.clone(),
                        items,
                        file_operations::Operation::Recycle,
                    );
                }
                return Ok(());
            }
            Action::OpenFolderTab(path) => return self.open_folder_tab(hwnd, path),
            Action::SwapDisplays(first, second) => return self.swap_displays(first, second),
            Action::SaveDisplayProfile => return self.display_profile(hwnd, true),
            Action::RestoreDisplayProfile => return self.display_profile(hwnd, false),
            Action::CopyItems(paths) => {
                return window::copy_files(&paths).map_err(|error| error.to_string());
            }
            Action::PasteReferences => {
                let paths = window::clipboard_files();
                if paths.is_empty() {
                    return Ok(());
                }
                return self.handle(Event::Drop(hwnd, None, paths));
            }
            Action::Create => return self.new_fence(cursor(), None, None, true),
            Action::Draw => return self.command(Command::Draw),
            Action::SelectFences => return self.start_drawing(true),
            Action::Undo => return self.undo(),
            Action::Redo => return self.redo(),
            Action::Peek => return self.peek(),
            Action::ToggleHidden => {
                self.set_hidden(!self.hidden);
                return Ok(());
            }
            Action::SaveSnapshot => return self.snapshot(hwnd, true),
            Action::RestoreSnapshot => return self.snapshot(hwnd, false),
            Action::Import => return self.import(hwnd),
            Action::Export => {
                if let Some(path) = system::pick_export(hwnd) {
                    system::save(&path, &self.layout)?;
                }
                return Ok(());
            }
            Action::Smart(preset) => return self.smart(hwnd, preset),
            Action::ManageRules => return self.manage_rules(hwnd),
            Action::OrganizeDesktop => {
                self.plan_organization(system::desktop_folder()?);
                return Ok(());
            }
            Action::OrganizeFolder => {
                if let Some(path) = system::pick_folder(hwnd) {
                    self.plan_organization(path);
                }
                return Ok(());
            }
            Action::ToggleEmptyFences => {
                self.reveal_empty = !self.reveal_empty;
                self.sync_visibility();
                return Ok(());
            }
            Action::NewNote => {
                if let Some(text) = interface::text(
                    &self.look,
                    "Create note",
                    String::new(),
                    "Write a note or start a to-do with [ ]",
                    true,
                ) {
                    if text.len() > 32768 {
                        return Err("The note is longer than 32 KB.".into());
                    }
                    return self.new_zone(
                        cursor(),
                        None,
                        ZoneContent::Note { text },
                        Some("Notes".into()),
                        true,
                    );
                }
                return Ok(());
            }
            Action::NewClock => {
                return self.new_zone(
                    cursor(),
                    None,
                    ZoneContent::Clock,
                    Some("Clock".into()),
                    true,
                );
            }
            Action::NewScript => return self.configure_script(hwnd, None),
            Action::Settings | Action::FenceOptions => {
                if let Some(look) = self.look_file.refresh() {
                    self.host_look = look;
                    self.refresh_look();
                }
                let current = matches!(action, Action::FenceOptions)
                    .then(|| {
                        self.index(hwnd)
                            .map(|index| self.active(&self.panels[index].id).to_owned())
                    })
                    .flatten();
                let fences = self
                    .layout
                    .zones
                    .iter()
                    .map(|zone| interface::FenceOptions {
                        id: zone.id.clone(),
                        title: zone.title.clone(),
                        style: zone.style,
                        title_icon: zone.title_icon.clone(),
                        font: zone.font.clone(),
                    })
                    .collect();
                if let Some(settings) = interface::settings(
                    self.layout.appearance(),
                    &self.host_look,
                    self.look_file.available(),
                    fences,
                    current,
                ) {
                    for fence in settings.fences {
                        if let Some(zone) = self.layout.zone_mut(&fence.id) {
                            if zone.style.item_view != fence.style.item_view
                                || zone.style.group_by_date != fence.style.group_by_date
                            {
                                self.scroll.remove(&fence.id);
                            }
                            zone.style = fence.style;
                            zone.title_icon = fence.title_icon;
                            zone.font = fence.font;
                        }
                    }
                    self.refresh_folders();
                    self.apply_appearance(settings.appearance)?;
                }
                return Ok(());
            }
            Action::Quit => {
                if self.portal_busy.load(std::sync::atomic::Ordering::Acquire) {
                    return Err(
                        "Finish or cancel the Windows file operation before exiting.".into(),
                    );
                }
                if self.dirty {
                    self.save()?;
                }
                // SAFETY: Posts WM_QUIT to this UI thread's message queue.
                unsafe {
                    PostQuitMessage(0);
                }
                return Ok(());
            }
            Action::NewFolder => {
                if let Some(folder) = system::pick_folder(hwnd) {
                    return self.new_fence(cursor(), None, Some(folder), true);
                }
                return Ok(());
            }
            Action::Open(path)
                if path.is_dir()
                    && self.portal_visit(hwnd, |history| history.open(path.clone())) =>
            {
                return Ok(());
            }
            Action::Open(path) | Action::Explorer(path) => {
                return if system::open_path(hwnd, &path) {
                    Ok(())
                } else {
                    Err(format!("Could not open {}.", path.display()))
                };
            }
            _ => {}
        }
        let Some(index) = self.index(hwnd) else {
            return Ok(());
        };
        let owner = self.panels[index].id.clone();
        let active = self.active(&owner).to_owned();
        match action {
            Action::EditScript => return self.configure_script(hwnd, Some(&active)),
            Action::RunScript => {
                if self.start_script(&active) {
                    self.draw(index);
                }
                return Ok(());
            }
            Action::StopScript => {
                self.scripts.remove(&active);
                self.draw(index);
                return Ok(());
            }
            Action::Rename => {
                self.editor.take();
                let panel = &mut self.panels[index];
                panel.open = true;
                panel.progress = 1.;
                panel.shown = panel.full;
                panel.hover_lost = None;
                panel.place();
                self.draw(index);
                let scene = window::scene(hwnd).expect("fence title");
                self.editor = Some(
                    rename::Editor::open(hwnd, self.panels[index].shown, &scene)
                        .map_err(|error| error.to_string())?,
                );
                return Ok(());
            }
            Action::Filter => {
                let initial = self.filters.get(&active).cloned().unwrap_or_default();
                if let Some(text) = interface::text(
                    &self.look,
                    "Filter this fence",
                    initial,
                    "Type part of a file name",
                    false,
                ) {
                    self.filters.insert(active.clone(), text.trim().to_owned());
                    self.scroll.remove(&active);
                    self.draw(index);
                }
                return Ok(());
            }
            Action::Navigate(direction) => {
                self.portal_visit(hwnd, |history| match direction {
                    Navigate::Back => history.back(),
                    Navigate::Forward => history.forward(),
                    Navigate::Up => history.up(),
                });
                return Ok(());
            }
            Action::Roll => {
                let panel = &mut self.panels[index];
                if panel.edge.is_some() {
                    panel.dock_open = !panel.dock_open;
                    panel.rolled = false;
                } else {
                    panel.rolled = !panel.rolled;
                }
                panel.open = panel.foldable_edge().is_none();
                panel.armed = false;
                panel.hover_started = None;
                panel.hover_lost = None;
                let zone = self.layout.zone_mut(&owner).expect("panel owner");
                zone.rolled = panel.rolled;
                zone.dock_open = panel.dock_open;
                self.draw(index);
                return self.save();
            }
            Action::Lock => {
                let zone = self.layout.zone_mut(&owner).expect("panel owner");
                zone.locked = !zone.locked;
                self.draw(index);
                return self.save();
            }
            Action::KeepVisible => {
                let zone = self.layout.zone_mut(&owner).expect("panel owner");
                zone.keep_visible = !zone.keep_visible;
                self.set_hidden(self.hidden);
                return self.save();
            }
            Action::Desktop(desktop) => {
                self.layout.zone_mut(&owner).expect("panel owner").desktop = desktop;
                self.set_hidden(self.hidden);
                return self.save();
            }
            Action::Fit => return self.fit(index),
            Action::SmallIcons => return self.zoom(hwnd, -120),
            Action::LargeIcons => return self.zoom(hwnd, 120),
            Action::Rule(ref path) => return self.add_rule(hwnd, &active, Some(path)),
            Action::NewRule => return self.add_rule(hwnd, &active, None),
            Action::EditSmart => return self.edit_smart(hwnd, &active),
            Action::ClearRules => {
                self.layout.rules.retain(|rule| rule.target != active);
            }
            Action::EditNote => {
                let zone = self.layout.zone_mut(&active).expect("active fence");
                if let ZoneContent::Note { text } = &mut zone.content
                    && let Some(value) = interface::text(
                        &self.look,
                        "Edit note",
                        text.clone(),
                        "Start a to-do with [ ]",
                        true,
                    )
                {
                    if value.len() > 32768 {
                        return Err("The note is longer than 32 KB.".into());
                    }
                    *text = value;
                    self.scroll.remove(&active);
                }
            }
            Action::MoveReferences {
                ref paths,
                ref target,
            } => {
                if target != &active
                    && let Some(Zone {
                        content: ZoneContent::Group { items },
                        ..
                    }) = self.layout.zone_mut(target)
                {
                    paths::extend_references(items, paths.clone());
                    if let Some(Zone {
                        content: ZoneContent::Group { items },
                        ..
                    }) = self.layout.zone_mut(&active)
                    {
                        let moved: HashSet<_> = paths.iter().map(|path| paths::key(path)).collect();
                        items.retain(|item| !moved.contains(&paths::key(item)));
                    }
                }
            }
            _ => {}
        }
        if let Action::Merge(target) = &action {
            self.layout.merge(&owner, target);
        } else if let Action::Tab(id) = &action {
            if self.marquee.as_ref().is_some_and(|band| band.hwnd == hwnd) {
                self.end_marquee(hwnd);
            }
            if self
                .reference_drag
                .as_ref()
                .is_some_and(|drag| drag.hwnd == hwnd)
            {
                self.reference_drag = None;
                window::release(hwnd);
            }
            if self
                .scroll_drag
                .as_ref()
                .is_some_and(|drag| drag.hwnd == hwnd)
            {
                self.scroll_drag = None;
                window::release(hwnd);
            }
            self.layout.select(id);
        } else if matches!(action, Action::Detach) {
            self.layout.detach(&active);
        } else if matches!(action, Action::Remove) {
            // SAFETY: Only a local modal confirmation is shown and the fixed strings are terminated.
            if unsafe {
                MessageBoxW(
                    Some(hwnd),
                    w!("Remove this fence from the layout?"),
                    w!("RustyFences"),
                    MB_YESNO | MB_ICONQUESTION,
                )
            } != IDYES
            {
                return Ok(());
            }
            self.layout.remove(&active);
        } else {
            let zone = self.layout.zone_mut(&active).expect("active zone");
            match action {
                Action::CustomIcon => {
                    if let Some(path) = system::pick_icon(hwnd) {
                        zone.title_icon = Some(path);
                    }
                }
                Action::AutoIcon | Action::NoIcon => {
                    zone.title_icon = None;
                    zone.style.auto_title_icon = matches!(action, Action::AutoIcon);
                }
                Action::Color => {
                    if let Some(color) = system::pick_color(
                        hwnd,
                        zone.style.color.unwrap_or_else(|| self.look.accent()),
                    ) {
                        zone.style.color = Some(color);
                    }
                }
                Action::ResetColor => zone.style.color = None,
                Action::View(view) => {
                    if zone.style.item_view != view {
                        zone.style.item_view = view;
                        self.scroll.remove(&active);
                    }
                }
                Action::Names(show) => zone.style.show_names = show,
                Action::PortalCopyDrop if matches!(zone.content, ZoneContent::Folder { .. }) => {
                    zone.style.portal_copy_drop = !zone.style.portal_copy_drop;
                }
                Action::PortalMoveDrop if matches!(zone.content, ZoneContent::Folder { .. }) => {
                    zone.style.portal_move_drop = !zone.style.portal_move_drop;
                }
                Action::PortalRecycle if matches!(zone.content, ZoneContent::Folder { .. }) => {
                    zone.style.portal_recycle = !zone.style.portal_recycle;
                }
                Action::Folder => {
                    if let Some(path) = system::pick_folder(hwnd) {
                        zone.content = ZoneContent::Folder { path };
                        self.portals.remove(&active);
                        self.scroll.remove(&active);
                        self.layout.rules.retain(|rule| rule.target != active);
                    }
                }
                Action::RemoveItems(paths) => {
                    if let ZoneContent::Group { items } = &mut zone.content {
                        let removed: HashSet<_> =
                            paths.iter().map(|path| paths::key(path)).collect();
                        items.retain(|item| !removed.contains(&paths::key(item)));
                        paths::extend_references(&mut self.layout.rule_exclusions, paths);
                    }
                }
                Action::Sort(sort) => zone.style.set_sort(sort),
                Action::ReverseSort => zone.style.reverse = !zone.style.reverse,
                Action::GroupDate => {
                    zone.style.set_group_by_date(!zone.style.group_by_date);
                    self.scroll.remove(&active);
                }
                Action::FoldersFirst => zone.style.folders_first = !zone.style.folders_first,
                _ => {}
            }
        }
        self.scroll.retain(|id, _| self.layout.zone(id).is_some());
        self.selections
            .retain(|id, _| self.layout.zone(id).is_some());
        self.selected_fences
            .retain(|id| self.layout.zone(id).is_some());
        self.scripts.retain(|id, _| self.layout.zone(id).is_some());
        self.update_assignments();
        self.reconcile()?;
        self.save()
    }

    fn apply_appearance(&mut self, appearance: Appearance) -> Result<(), String> {
        let material = appearance.material;
        self.layout.appearance = Some(appearance);
        self.refresh_look();
        self.refresh_folders();
        let material = self.look.material(material);
        for index in 0..self.panels.len() {
            self.panels[index].sync_material(material, self.look.dark());
            self.draw(index);
        }
        self.sync_visibility();
        self.save()
    }

    fn refresh_look(&mut self) {
        self.interaction = self
            .layout
            .appearance
            .as_ref()
            .map_or_else(Default::default, |a| a.interaction);
        self.look = self.host_look.resolved(&self.layout.appearance());
        self.look.apply_glass();
    }

    fn refresh_display(&mut self) {
        for index in 0..self.panels.len() {
            let panel = &mut self.panels[index];
            let dpi = dpi(panel.hwnd);
            if panel.dpi != dpi
                && let Some(backdrop) = &panel.backdrop
            {
                backdrop.update(self.look.dark(), dpi);
            }
            panel.dpi = dpi;
            if self
                .drag
                .as_ref()
                .is_none_or(|drag| !drag.includes(panel.hwnd))
            {
                let zone = self.layout.zone(&panel.id).expect("panel owner");
                panel.full = place_zone(
                    zone.bounds,
                    zone.dock,
                    system::work_for(zone.bounds),
                    panel.dpi,
                );
            }
            self.draw(index);
        }
    }

    fn tick(&mut self) -> Result<(), String> {
        let now = Instant::now();
        let time = now.duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        if self.drawing.is_some() {
            self.tooltip.reset();
            // SAFETY: Only reads the current state of Escape so the overlay can also cancel if it lost focus.
            if unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } < 0 {
                self.end_drawing(None)?;
            }
            return Ok(());
        }
        if now.duration_since(self.last_desktop) >= Duration::from_millis(330)
            && self.drag.is_none()
        {
            self.last_desktop = now;
            self.poll_desktops();
            self.anchor();
        }
        if let Ok(desktops) = self.desktop_rx.try_recv() {
            self.desktop_pending = false;
            if self.desktops.current != desktops.current {
                let initial = self.desktops.current.is_none();
                self.desktops = desktops;
                if initial {
                    self.set_hidden(self.hidden);
                } else {
                    self.recreate_panels()?;
                }
            } else if self.desktops != desktops {
                self.desktops = desktops;
                self.set_hidden(self.hidden);
            }
        }
        let mut refresh = icons::collect() | self.tick_scripts(now);
        self.finish_organization()?;
        while let Ok(outcome) = self.portal_rx.try_recv() {
            if let Some(folder) = self.folders.get_mut(&Source::Folder(outcome.folder)) {
                folder.invalidate();
            }
            self.refresh_folders();
            if let Err(error) = outcome.result {
                if self.exit_pending {
                    eprintln!("RustyFences: {error}");
                } else {
                    report(Some(self.control), &error);
                }
            }
        }
        if self.exit_pending && !self.portal_busy.load(std::sync::atomic::Ordering::Acquire) {
            return self.action(self.control, Action::Quit);
        }
        if now.duration_since(self.last_refresh) >= Duration::from_secs(2) {
            self.last_refresh = now;
            if let Some(look) = self.look_file.refresh() {
                self.host_look = look;
                self.refresh_look();
                refresh = true;
            }
            self.refresh_folders();
            refresh |= self
                .layout
                .zones
                .iter()
                .any(|zone| matches!(zone.content, ZoneContent::Clock));
            if self.dirty && system::save(&self.path, &self.layout).is_ok() {
                self.dirty = false;
            }
        }
        refresh |= self.collect_folders(now);
        let point = cursor();
        // SAFETY: WindowFromPoint only inspects the window at a screen coordinate.
        let under = unsafe { WindowFromPoint(point) };
        self.tick_tab_hover(now, point, under)?;
        let scrolling = self.tick_panels(now, time, point, under, refresh);
        if self.interaction.file_tooltips
            && !scrolling
            && self.drag.is_none()
            && self.reference_drag.is_none()
            && self.marquee.is_none()
            && self.editor.is_none()
        {
            self.tooltip.tick(self.control, under, point, now);
        } else {
            self.tooltip.reset();
        }
        if scrolling
            || self.panels.iter().any(|panel| {
                panel.roll_edge().is_some() && panel.progress > 0. && panel.progress < 1.
            })
        {
            self.request_frame();
        }
        Ok(())
    }

    fn tick_panels(
        &mut self,
        now: Instant,
        time: f32,
        point: POINT,
        under: HWND,
        refresh: bool,
    ) -> bool {
        let material = self.look.material(self.layout.appearance().material);
        let dark = self.look.dark();
        let animate = self.look.animations();
        let roll_seconds = f32::from(self.interaction.roll_duration.clamp(140, 600)) / 1000.;
        let open_delay =
            Duration::from_millis(u64::from(self.interaction.hover_open_delay.min(2000)));
        let close_delay =
            Duration::from_millis(u64::from(self.interaction.hover_close_delay.min(2000)));
        let mut updates = vec![None; self.panels.len()];
        for (index, update) in updates.iter_mut().enumerate() {
            if !self.is_visible(&self.panels[index].id) {
                continue;
            }
            let panel = &mut self.panels[index];
            if self
                .drag
                .as_ref()
                .is_some_and(|drag| drag.includes(panel.hwnd))
                || self
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.owner == panel.hwnd)
            {
                continue;
            }
            let material_changed = panel.sync_material(material, dark);
            let thumb_dragged = self
                .scroll_drag
                .as_ref()
                .is_some_and(|drag| drag.hwnd == panel.hwnd);
            let hovered =
                thumb_dragged || under == panel.hwnd && panel.shown.contains(point.x, point.y);
            let title_hot = hovered
                && (panel.compact().is_some()
                    || point.y < panel.shown.y + px(HEADER, panel.dpi) as i32);
            let title_changed = title_hot != std::mem::replace(&mut panel.title_hot, title_hot);
            let previous = panel.compact();
            if panel.roll_edge().is_some() {
                let mut strip = panel.strip();
                let previous_show = tween(strip, panel.full, panel.progress);
                strip.y = strip
                    .y
                    .saturating_add(panel.shown.y.saturating_sub(previous_show.y));
                let on_title = hovered && strip.contains(point.x, point.y);
                if !strip.contains(point.x, point.y) {
                    panel.armed = true;
                }
                if panel.foldable_edge().is_none() {
                    panel.open = true;
                } else if self.interaction.hover_peek && on_title && panel.armed && !panel.open {
                    let start = panel.hover_started.get_or_insert(now);
                    if now.duration_since(*start) >= open_delay {
                        panel.open = true;
                    }
                } else {
                    panel.hover_started = None;
                }
                if panel.foldable_edge().is_none() || hovered && panel.open {
                    panel.hover_lost = None;
                } else if panel.open {
                    let lost = panel.hover_lost.get_or_insert(now);
                    if now.duration_since(*lost) >= close_delay {
                        panel.open = false;
                    }
                }
                let goal = if panel.open { 1. } else { 0. };
                if animate {
                    panel.progress += (goal - panel.progress)
                        .clamp(-time / (roll_seconds * 0.86), time / roll_seconds);
                } else {
                    panel.progress = goal;
                }
            } else {
                panel.progress = 1.;
            }
            *update = Some((
                hovered,
                material_changed || title_changed || previous != panel.compact(),
            ));
        }

        let push = self.expansion_offsets(&updates);
        let mut scrolling = false;
        for (index, update) in updates.into_iter().enumerate() {
            let Some((hovered, redraw)) = update else {
                continue;
            };
            let panel = &mut self.panels[index];
            let mut next = tween(panel.strip(), panel.full, panel.progress);
            if let Some(offset) = push.get(&index) {
                next.y = next.y.saturating_add_unsigned(*offset);
            }
            let changed = next != panel.shown;
            let rescaled = next.width != panel.shown.width || next.height != panel.shown.height;
            if changed {
                panel.shown = next;
                panel.place();
            }
            if refresh || redraw || rescaled && matches!(panel.progress, 0. | 1.) {
                self.draw(index);
            } else if rescaled {
                window::repaint(panel.hwnd);
            }
            scrolling |= self.update_scroll(index, time, hovered, animate);
        }
        scrolling
    }

    fn expansion_offsets(&self, updates: &[Option<(bool, bool)>]) -> HashMap<usize, u32> {
        if !self.interaction.push_expanded || self.drag.is_some() {
            return HashMap::new();
        }
        let settings = self.layout.appearance().snapping;
        let (indices, fences): (Vec<_>, Vec<_>) = updates
            .iter()
            .enumerate()
            .filter(|(_, update)| update.is_some())
            .map(|(index, _)| {
                let panel = &self.panels[index];
                let strip = panel.strip();
                let bounds = tween(strip, panel.full, panel.progress);
                let expanding =
                    panel.roll_edge() == Some(Edge::Top) && bounds.height > strip.height;
                let movable = panel.edge.is_none()
                    && self.layout.zone(&panel.id).is_some_and(|zone| !zone.locked);
                (
                    index,
                    rustyfences::placement::PushFence {
                        bounds,
                        display: system::work_for(panel.full),
                        expanding,
                        movable,
                        gap: px(settings.gap.min(32), panel.dpi),
                    },
                )
            })
            .unzip();
        indices
            .into_iter()
            .zip(rustyfences::placement::push_offsets(&fences))
            .filter(|&(_, offset)| offset > 0)
            .collect()
    }
}

fn place_zone(mut bounds: Bounds, edge: Option<Edge>, area: Bounds, dpi: u32) -> Bounds {
    bounds.width = bounds.width.max(px(MIN_WIDTH, dpi));
    bounds.height = bounds.height.max(px(MIN_HEIGHT, dpi));
    let bounds = bounds.fitted(area);
    edge.map(|edge| edge.anchor(bounds, area)).unwrap_or(bounds)
}

fn rectangle(a: POINT, b: POINT) -> Bounds {
    Bounds {
        x: a.x.min(b.x),
        y: a.y.min(b.y),
        width: a.x.abs_diff(b.x),
        height: a.y.abs_diff(b.y),
    }
}

fn tween(a: Bounds, b: Bounds, t: f32) -> Bounds {
    let t = t * t * (3. - 2. * t);
    let lerp = |a: i32, b: i32| (a as f32 + (b as f32 - a as f32) * t).round() as i32;
    Bounds {
        x: lerp(a.x, b.x),
        y: lerp(a.y, b.y),
        width: lerp(a.width as i32, b.width as i32) as u32,
        height: lerp(a.height as i32, b.height as i32) as u32,
    }
}

mod frame_clock;
mod glass;
mod icons;
mod interface;
mod menu;
mod pdf_thumbnail;
mod system;
#[cfg(test)]
mod tests;
mod view;
mod window;

use menu::{Mark, Row};
use rustyfences::layout::{
    Appearance, Bounds, Icon, ItemView, Layout, Material, Style, Zone, ZoneContent,
};
use rustyfences::placement::Edge;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use system::{Look, cursor, dpi, px};
use view::{HEADER, Hit, Scene, Tab};
use window::{Command, Event};
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub use pdf_thumbnail::run as pdf_thumbnail;

const MIN_WIDTH: u32 = 210;
const MIN_HEIGHT: u32 = 120;
const DOCK_DISTANCE: u32 = 18;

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
    let mut args = args.iter();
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
            Some("--theme") => {
                if let Some(theme) = args.next().and_then(|arg| arg.to_str())
                    && matches!(theme, "light" | "dark" | "black")
                {
                    look.theme = theme.into();
                }
            }
            Some("--lang") => {
                args.next();
            }
            _ => {}
        }
    }
    Ok((command, look))
}

pub fn run(args_os: &[OsString]) -> Result<(), String> {
    let (command, mut look) = args(args_os)?;
    let path = system::config_path()?;
    let mut identity = DefaultHasher::new();
    path.as_os_str()
        .to_string_lossy()
        .to_lowercase()
        .hash(&mut identity);
    let identity = identity.finish();
    let name = system::wide(format!("Local\\RustyFences.{identity:016x}"));
    let class = system::wide(format!("RustyFences.Controller.{identity:016x}"));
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
    let mut look_file = system::LookFile::new();
    if let Some(new) = look_file.refresh() {
        look = new;
    }
    window::register(&class).map_err(|error| error.to_string())?;
    let control = window::controller(&class).map_err(|error| error.to_string())?;
    let mut app = App::new(control, path, layout, look, look_file);
    app.frame_clock = frame_clock::Clock::spawn(control);
    window::tray(control, true);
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

struct Panel {
    id: String,
    hwnd: HWND,
    full: Bounds,
    shown: Bounds,
    edge: Option<Edge>,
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
            self.edge
        } else {
            None
        }
    }

    fn strip(&self) -> Bounds {
        self.edge
            .map(|edge| edge.strip(self.full, px(HEADER, self.dpi), px(174, self.dpi)))
            .unwrap_or(self.full)
    }
}

struct Drag {
    hwnd: HWND,
    start: POINT,
    base: Bounds,
    resize: bool,
    tab: Option<String>,
    moved: bool,
}
struct Drawing {
    hwnd: HWND,
    area: Bounds,
    start: Option<POINT>,
}

type FolderResult = (PathBuf, Result<Vec<PathBuf>, String>);
#[derive(Default)]
struct Folder {
    entries: Vec<PathBuf>,
    note: Option<String>,
    loading: bool,
}

#[derive(Clone)]
enum Action {
    Create,
    Draw,
    Quit,
    Rename,
    Remove,
    Detach,
    Merge(String),
    Tab(String),
    CustomIcon,
    AutoIcon,
    Color,
    ResetColor,
    View(ItemView),
    Names(Option<bool>),
    Settings,
    Folder,
    NewFolder,
    Open(PathBuf),
    RemoveItem(PathBuf),
    Sort,
}

struct App {
    control: HWND,
    path: PathBuf,
    layout: Layout,
    host_look: Look,
    look: Look,
    look_file: system::LookFile,
    panels: Vec<Panel>,
    scroll: HashMap<String, usize>,
    drag: Option<Drag>,
    drawing: Option<Drawing>,
    last_tick: Instant,
    frame_clock: Option<frame_clock::Clock>,
    frame_pending: bool,
    last_desktop: Instant,
    last_refresh: Instant,
    dirty: bool,
    next_id: u64,
    folders: HashMap<PathBuf, Folder>,
    folder_tx: mpsc::Sender<FolderResult>,
    folder_rx: mpsc::Receiver<FolderResult>,
}

impl Drop for App {
    fn drop(&mut self) {
        self.frame_clock.take();
        if let Some(drawing) = self.drawing.take() {
            window::destroy(drawing.hwnd, false);
        }
        for panel in &mut self.panels {
            panel.backdrop = None;
            window::destroy(panel.hwnd, true);
        }
        window::tray(self.control, false);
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
        let (folder_tx, folder_rx) = mpsc::channel();
        let now = Instant::now();
        let appearance = layout.appearance();
        let look = host_look.resolved(&appearance);
        look.apply_glass();
        layout.appearance = Some(appearance);
        Self {
            control,
            path,
            layout,
            host_look,
            look,
            look_file,
            panels: Vec::new(),
            scroll: HashMap::new(),
            drag: None,
            drawing: None,
            last_tick: now,
            frame_clock: None,
            frame_pending: false,
            last_desktop: now,
            last_refresh: now,
            dirty: false,
            next_id: 1,
            folders: HashMap::new(),
            folder_tx,
            folder_rx,
        }
    }

    fn save(&mut self) -> Result<(), String> {
        self.dirty = true;
        system::save(&self.path, &self.layout)?;
        self.dirty = false;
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
        self.anchor();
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
        let shown = zone
            .dock
            .map(|edge| edge.strip(full, px(HEADER, dpi), px(174, dpi)))
            .unwrap_or(full);
        self.panels.push(Panel {
            id: zone.id.clone(),
            hwnd,
            full,
            shown,
            edge: zone.dock,
            dpi,
            progress: if zone.dock.is_some() { 0. } else { 1. },
            open: zone.dock.is_none(),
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
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            if software {
                let _ = windows::Win32::Graphics::Gdi::UpdateWindow(hwnd);
            }
        }
        Ok(())
    }

    fn anchor(&self) {
        let windows: Vec<_> = self
            .panels
            .iter()
            .flat_map(|panel| {
                std::iter::once(panel.hwnd)
                    .chain(panel.backdrop.as_ref().map(glass::Backdrop::hwnd))
            })
            .collect();
        system::sync_desktop(&windows, system::scratch_preview_property().as_deref());
    }

    fn refresh_folders(&mut self) {
        let paths: HashSet<_> = self
            .panels
            .iter()
            .filter_map(
                |panel| match &self.layout.zone(self.active(&panel.id))?.content {
                    ZoneContent::Folder { path } => Some(path.clone()),
                    _ => None,
                },
            )
            .collect();
        self.folders
            .retain(|path, entry| paths.contains(path) || entry.loading);
        for path in paths {
            let folder = self.folders.entry(path.clone()).or_default();
            if folder.loading {
                continue;
            }
            folder.loading = true;
            let tx = self.folder_tx.clone();
            std::thread::spawn(move || {
                let result = std::fs::read_dir(&path)
                    .map(|entries| {
                        let mut paths: Vec<_> = entries
                            .filter_map(Result::ok)
                            .map(|entry| entry.path())
                            .collect();
                        paths.sort_by_cached_key(|path| {
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_lowercase()
                        });
                        paths
                    })
                    .map_err(|error| error.to_string());
                let _ = tx.send((path, result));
            });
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
                image: zone
                    .title_icon
                    .clone()
                    .or_else(|| match &zone.content {
                        ZoneContent::Group { items } => items.first().cloned(),
                        ZoneContent::Folder { path } => Some(path.clone()),
                    })
                    .or_else(|| std::env::current_exe().ok()),
                custom_picture: zone.title_icon.is_some(),
            })
            .collect();
        let selected = tabs.iter().position(|tab| tab.id == active).unwrap_or(0);
        let scroll = self.scroll.get(active).copied().unwrap_or(0);
        let (paths, folder, note) = match &zone.content {
            ZoneContent::Group { items } => (items.clone(), false, None),
            ZoneContent::Folder { path } => match self.folders.get(path) {
                Some(folder) => (folder.entries.clone(), true, folder.note.clone()),
                None => (Vec::new(), true, Some("Loading folder…".into())),
            },
        };
        let appearance = self.layout.appearance();
        let show_names = style.show_names.unwrap_or(!appearance.hide_file_names);
        let look = self.look.clone();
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
        let mut scene = Scene {
            tabs,
            active: selected,
            paths,
            scroll,
            folder,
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
            full: panel.edge.is_some().then_some(panel.full),
            compact: panel.compact(),
            dpi: panel.dpi,
        };
        scene.scroll = scene.scroll.min(scene.max_scroll(panel.shown));
        window::SCENES.with_borrow_mut(|scenes| {
            scenes.insert(panel.hwnd.0 as isize, Rc::new(scene));
        });
        window::repaint(panel.hwnd);
    }

    fn command(&mut self, command: Command) -> Result<(), String> {
        match command {
            Command::Open if self.layout.zones.is_empty() => {
                self.new_fence(cursor(), None, None, true)
            }
            Command::Open => Ok(()),
            Command::Create(point) => self.new_fence(point, None, None, false),
            Command::Draw => self.start_drawing(),
            Command::Settings => self.action(self.control, Action::Settings),
        }
    }

    fn new_fence(
        &mut self,
        point: POINT,
        drawn: Option<Bounds>,
        folder: Option<PathBuf>,
        centered: bool,
    ) -> Result<(), String> {
        while self
            .layout
            .zone(&format!("fence-{}", self.next_id))
            .is_some()
        {
            self.next_id += 1;
        }
        let id = format!("fence-{}", self.next_id);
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
        let title = folder
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("Fence {}", self.next_id));
        let bounds = place_zone(bounds, None, area, 96);
        let dock = if !centered {
            bounds.snapped(area, DOCK_DISTANCE)
        } else {
            None
        };
        let content = folder.map_or_else(
            || ZoneContent::Group { items: Vec::new() },
            |path| ZoneContent::Folder { path },
        );
        self.layout.zones.push(Zone {
            id: id.clone(),
            title,
            bounds,
            dock,
            content,
            title_icon: None,
            style: Style::default(),
        });
        self.next_id += 1;
        if let Err(error) = self.add_panel(&id) {
            self.layout.remove(&id);
            return Err(error);
        }
        self.anchor();
        self.refresh_folders();
        self.save()
    }

    fn start_drawing(&mut self) -> Result<(), String> {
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
                let rows = vec![
                    Row::item("Create fence", Mark::Add, Action::Create),
                    Row::item("Draw fence…", Mark::Draw, Action::Draw),
                    Row::item(
                        "Create folder fence…",
                        Mark::Icon(Icon::Folder),
                        Action::NewFolder,
                    ),
                    Row::Separator,
                    Row::item("Settings…", Mark::Settings, Action::Settings),
                    Row::item("Exit RustyFences", Mark::Close, Action::Quit),
                ];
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
            Event::Press(hwnd, point) => self.press(hwnd, point),
            Event::Move(hwnd, _) if self.drag.as_ref().is_some_and(|drag| drag.hwnd == hwnd) => {
                self.drag_move()
            }
            Event::Release(hwnd, _) if self.drag.as_ref().is_some_and(|drag| drag.hwnd == hwnd) => {
                self.drag_end(true)?
            }
            Event::Release(hwnd, point) => self.click(hwnd, point)?,
            Event::Cancel(hwnd) if self.drag.as_ref().is_some_and(|drag| drag.hwnd == hwnd) => {
                self.drag_end(false)?
            }
            Event::Double(hwnd, point) => {
                if let Some((Hit::Item(item), scene)) = self.hit(hwnd, point) {
                    self.action(hwnd, Action::Open(scene.paths[item].clone()))?;
                }
            }
            Event::Context(hwnd, point) => {
                self.context(hwnd, point)?;
                self.anchor();
            }
            Event::Drop(hwnd, paths) => {
                if let Some(index) = self.index(hwnd) {
                    let id = self.active(&self.panels[index].id).to_owned();
                    if let Some(Zone {
                        content: ZoneContent::Group { items },
                        ..
                    }) = self.layout.zone_mut(&id)
                    {
                        let mut known: HashSet<_> = items.iter().cloned().collect();
                        items.extend(
                            paths
                                .into_iter()
                                .filter(|path| path.is_absolute() && known.insert(path.clone())),
                        );
                        self.draw(index);
                        self.save()?;
                    }
                }
            }
            Event::Wheel(hwnd, delta) => {
                if let Some(index) = self.index(hwnd) {
                    let id = self.active(&self.panels[index].id).to_owned();
                    let scroll = self.scroll.entry(id).or_default();
                    window::SCENES.with_borrow(|scenes| {
                        if let Some(scene) = scenes.get(&(hwnd.0 as isize)) {
                            let rows = i32::from(delta) * 3 / 120;
                            *scroll = scroll
                                .saturating_add_signed(-rows as isize)
                                .min(scene.max_scroll(self.panels[index].shown));
                        }
                    });
                    self.draw(index);
                }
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
        let Some(index) = self.index(hwnd) else {
            return;
        };
        let Some((hit, scene)) = self.hit(hwnd, point) else {
            return;
        };
        if matches!(hit, Hit::Title | Hit::Resize | Hit::Tab(_)) {
            self.drag = Some(Drag {
                hwnd,
                start: cursor(),
                base: self.panels[index].full,
                resize: matches!(hit, Hit::Resize),
                tab: match hit {
                    Hit::Tab(index) => Some(scene.tabs[index].id.clone()),
                    _ => None,
                },
                moved: false,
            });
            window::capture(hwnd);
        }
    }

    fn click(&mut self, hwnd: HWND, point: POINT) -> Result<(), String> {
        let Some((hit, scene)) = self.hit(hwnd, point) else {
            return Ok(());
        };
        match hit {
            Hit::Menu => self.context(hwnd, cursor())?,
            Hit::Tabs => {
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
            _ => {}
        }
        Ok(())
    }

    fn drag_move(&mut self) {
        let Some(drag) = &mut self.drag else { return };
        let point = cursor();
        let (dx, dy) = (point.x - drag.start.x, point.y - drag.start.y);
        if !drag.moved && dx.abs().max(dy.abs()) < 4 {
            return;
        }
        drag.moved = true;
        if drag.tab.is_some() {
            return;
        }
        let index = self
            .panels
            .iter()
            .position(|panel| panel.hwnd == drag.hwnd)
            .expect("dragged panel");
        let panel = &mut self.panels[index];
        let mut next = drag.base;
        if drag.resize {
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
        panel.open = true;
        panel.progress = 1.;
        let compact = panel.edge.take().is_some();
        panel.full = next;
        panel.shown = next;
        panel.place();
        if compact {
            self.draw(index);
        }
    }

    fn drag_end(&mut self, commit: bool) -> Result<(), String> {
        self.finish_drag(cursor(), commit)
    }

    fn finish_drag(&mut self, point: POINT, commit: bool) -> Result<(), String> {
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        window::release(drag.hwnd);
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
        let target = self.drop_target(drag.hwnd, point);
        if commit
            && !drag.resize
            && let Some((target, slot)) = target
        {
            self.layout.merge_at(&id, &target, slot);
            self.reconcile()?;
        } else {
            let panel = &mut self.panels[index];
            let area = if drag.resize {
                system::work_for(drag.base)
            } else {
                system::work_at(point)
            };
            let fitted = place_zone(panel.full, None, area, panel.dpi);
            let edge = fitted.snapped(area, px(DOCK_DISTANCE, panel.dpi));
            panel.full = edge.map(|edge| edge.anchor(fitted, area)).unwrap_or(fitted);
            panel.edge = edge;
            panel.open = edge.is_none();
            panel.armed = false;
            panel.hover_started = None;
            panel.hover_lost = None;
            let zone = self.layout.zone_mut(&id).expect("panel owner");
            zone.bounds = panel.full;
            zone.dock = edge;
            self.draw(index);
            self.anchor();
        }
        self.save()
    }

    fn drop_target(&self, dragged: HWND, point: POINT) -> Option<(String, usize)> {
        let panel = self
            .panels
            .iter()
            .rev()
            .filter(|panel| panel.hwnd != dragged)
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
            rows.push(Row::item("Open", Mark::Open, Action::Open(path.clone())));
            if !scene.folder {
                rows.push(Row::item(
                    "Remove from fence",
                    Mark::Remove,
                    Action::RemoveItem(path),
                ));
            }
            rows.push(Row::Separator);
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
        if scene.folder || scene.paths.is_empty() {
            rows.push(Row::item(
                "Choose folder…",
                Mark::Icon(Icon::Folder),
                Action::Folder,
            ));
        }
        if !scene.folder && scene.paths.len() > 1 {
            rows.push(Row::item("Sort by name", Mark::Sort, Action::Sort));
        }
        rows.extend([
            Row::Separator,
            Row::item("Create fence", Mark::Add, Action::Create),
            Row::item("Draw fence…", Mark::Draw, Action::Draw),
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

    fn menu<T>(&self, owner: HWND, point: POINT, rows: Vec<Row<T>>) -> Option<T> {
        // SAFETY: A context click belongs to one of this process's windows.
        unsafe {
            let _ = SetForegroundWindow(owner);
        }
        interface::menu(
            rows,
            &self.look,
            point,
            self.look.material(Material::Host) == Material::LiquidGlass,
        )
    }

    fn action(&mut self, hwnd: HWND, action: Action) -> Result<(), String> {
        match action {
            Action::Create => return self.new_fence(cursor(), None, None, true),
            Action::Draw => return self.command(Command::Draw),
            Action::Settings => {
                if let Some(look) = self.look_file.refresh() {
                    self.host_look = look;
                    self.refresh_look();
                }
                if let Some(appearance) = interface::settings(
                    self.layout.appearance(),
                    &self.host_look,
                    self.look_file.available(),
                ) {
                    self.apply_appearance(appearance)?;
                }
                return Ok(());
            }
            Action::Quit => {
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
            Action::Open(path) => {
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
        if let Action::Merge(target) = &action {
            self.layout.merge(&owner, target);
        } else if let Action::Tab(id) = &action {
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
                Action::Rename => {
                    if let Some(title) = window::rename(hwnd, &zone.title) {
                        zone.title = title;
                    }
                }
                Action::CustomIcon => {
                    if let Some(path) = system::pick_icon(hwnd) {
                        zone.title_icon = Some(path);
                    }
                }
                Action::AutoIcon => zone.title_icon = None,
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
                Action::Folder => {
                    if let Some(path) = system::pick_folder(hwnd) {
                        zone.content = ZoneContent::Folder { path };
                    }
                }
                Action::RemoveItem(path) => {
                    if let ZoneContent::Group { items } = &mut zone.content {
                        items.retain(|item| item != &path);
                    }
                }
                Action::Sort => {
                    if let ZoneContent::Group { items } = &mut zone.content {
                        items.sort_by_cached_key(|path| {
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_lowercase()
                        });
                    }
                }
                _ => {}
            }
        }
        self.scroll.retain(|id, _| self.layout.zone(id).is_some());
        self.reconcile()?;
        self.save()
    }

    fn apply_appearance(&mut self, appearance: Appearance) -> Result<(), String> {
        let material = appearance.material;
        self.layout.appearance = Some(appearance);
        self.refresh_look();
        let material = self.look.material(material);
        for index in 0..self.panels.len() {
            self.panels[index].sync_material(material, self.look.dark());
            self.draw(index);
        }
        self.save()
    }

    fn refresh_look(&mut self) {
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
                .is_none_or(|drag| drag.hwnd != panel.hwnd)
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
            self.anchor();
        }
        let mut refresh = icons::collect();
        if now.duration_since(self.last_refresh) >= Duration::from_secs(2) {
            self.last_refresh = now;
            if let Some(look) = self.look_file.refresh() {
                self.host_look = look;
                self.refresh_look();
                refresh = true;
            }
            self.refresh_folders();
            if self.dirty && system::save(&self.path, &self.layout).is_ok() {
                self.dirty = false;
            }
        }
        while let Ok((path, result)) = self.folder_rx.try_recv() {
            if let Some(folder) = self.folders.get_mut(&path) {
                folder.loading = false;
                let (entries, note) = match result {
                    Ok(paths) => (paths, None),
                    Err(error) => (Vec::new(), Some(error)),
                };
                refresh |= entries != folder.entries || note != folder.note;
                folder.entries = entries;
                folder.note = note;
            }
        }
        let point = cursor();
        // SAFETY: WindowFromPoint only inspects the window at a screen coordinate.
        let under = unsafe { WindowFromPoint(point) };
        self.tick_panels(now, time, point, under, refresh);
        if let Some(clock) = &self.frame_clock
            && self
                .panels
                .iter()
                .any(|panel| panel.edge.is_some() && panel.progress > 0. && panel.progress < 1.)
        {
            self.frame_pending = true;
            clock.request();
        }
        Ok(())
    }

    fn tick_panels(&mut self, now: Instant, time: f32, point: POINT, under: HWND, refresh: bool) {
        let material = self.look.material(self.layout.appearance().material);
        let dark = self.look.dark();
        let animate = self.look.animations();
        for index in 0..self.panels.len() {
            let panel = &mut self.panels[index];
            if self
                .drag
                .as_ref()
                .is_some_and(|drag| drag.hwnd == panel.hwnd)
            {
                continue;
            }
            let material_changed = panel.sync_material(material, dark);
            let hovered = under == panel.hwnd && panel.shown.contains(point.x, point.y);
            let previous = panel.compact();
            if panel.edge.is_some() {
                let strip = panel.strip();
                let on_title = hovered && strip.contains(point.x, point.y);
                if !strip.contains(point.x, point.y) {
                    panel.armed = true;
                }
                if on_title && panel.armed && !panel.open {
                    let start = panel.hover_started.get_or_insert(now);
                    if now.duration_since(*start) >= Duration::from_millis(140) {
                        panel.open = true;
                    }
                } else {
                    panel.hover_started = None;
                }
                if hovered && panel.open {
                    panel.hover_lost = None;
                } else if panel.open {
                    let lost = panel.hover_lost.get_or_insert(now);
                    if now.duration_since(*lost) >= Duration::from_millis(210) {
                        panel.open = false;
                    }
                }
                let goal = if panel.open { 1. } else { 0. };
                if animate {
                    panel.progress += (goal - panel.progress).clamp(-time / 0.15, time / 0.15);
                } else {
                    panel.progress = goal;
                }
            }
            let next = tween(panel.strip(), panel.full, panel.progress);
            let changed = next != panel.shown;
            if changed {
                panel.shown = next;
                panel.place();
            }
            if refresh
                || material_changed
                || previous != panel.compact()
                || changed && matches!(panel.progress, 0. | 1.)
            {
                self.draw(index);
            } else if changed {
                window::repaint(panel.hwnd);
            }
        }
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

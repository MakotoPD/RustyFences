use super::file_operations::Operation;
use super::selection::Modifiers;
use super::system::{cursor, wide};
use super::view::{self, DropMode, Scene};
use rustyfences::layout::Bounds;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, InvalidateRect, ScreenToClient};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::{COPYDATASTRUCT, RegisterClipboardFormatW};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{
    MK_CONTROL, MK_LBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, Ref, implement, w};

const TRAY: u32 = WM_APP + 1;
const WAKE: u32 = WM_APP + 2;
pub const FRAME: u32 = WM_APP + 3;
const IPC: usize = 0x5246_454e;
const APP_ICON: usize = 1;
const FENCE: PCWSTR = w!("RustyFences.Fence");
const GUIDE: PCWSTR = w!("RustyFences.Guide");
const DRAW: PCWSTR = w!("RustyFences.Draw");
const GLASS: PCWSTR = w!("RustyFences.GlassBackdrop");

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Open,
    Create(POINT),
    Draw,
    Settings,
    Peek,
    ToggleHidden,
    DesktopClick,
    Undo,
    Redo,
    Hide,
    Show,
    SelectFences,
    Quit,
    PrepareUninstall,
}

pub enum Event {
    Command(Command),
    DesktopOrder,
    Tick,
    Frame,
    Tray,
    TrayRestart,
    Close(HWND),
    Press(HWND, POINT),
    ItemPress(HWND, POINT, Modifiers),
    Release(HWND, POINT),
    Move(HWND, POINT),
    Double(HWND, POINT),
    Context(HWND, POINT),
    Wheel(HWND, i16),
    Zoom(HWND, i16),
    Key(HWND, Key),
    Character(HWND, u16),
    Cancel(HWND),
    Focus(HWND, bool),
    FinishName(HWND, bool),
    Drop(HWND, Option<String>, Vec<PathBuf>),
    MoveDrop(String, String, Vec<PathBuf>),
    PortalDrop {
        id: String,
        folder: PathBuf,
        items: Vec<PathBuf>,
        operation: Operation,
    },
    Refresh,
    GlassPaintFailed(HWND),
}

#[derive(Clone, Copy)]
pub enum Key {
    Undo,
    Redo,
    Filter,
    Cycle(bool),
    NextFence(bool),
    Back,
    Forward,
    Up,
    Rename,
    RecycleSelection,
    Escape,
    SelectAll,
    CopySelection,
    PasteReferences,
    OpenSelection,
    ToggleSelection,
    PreviewSelection,
    MoveSelection(VIRTUAL_KEY, Modifiers),
    Properties,
    ContextForSelection,
    Backspace,
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static SCENES: RefCell<HashMap<isize, Rc<Scene>>> = RefCell::new(HashMap::new());
    pub static DRAW_BOX: Cell<Option<Bounds>> = const { Cell::new(None) };
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
    static GUIDE_PAINT: RefCell<HashMap<isize, [u8; 3]>> = RefCell::new(HashMap::new());
    static DRAG_ORIGIN: RefCell<Option<String>> = const { RefCell::new(None) };
    static INTERNAL_DRAG: Cell<bool> = const { Cell::new(false) };
    pub(super) static UNINSTALL_REQUESTED: Cell<bool> = const { Cell::new(false) };
}

pub fn scene(hwnd: HWND) -> Option<Rc<Scene>> {
    SCENES.with_borrow(|scenes| scenes.get(&(hwnd.0 as isize)).cloned())
}

pub fn show_scene(hwnd: HWND, scene: Scene) {
    let scene = Rc::new(scene);
    let previous = SCENES.with_borrow_mut(|scenes| scenes.insert(hwnd.0 as isize, scene.clone()));
    let title = &scene.tabs[scene.active].title;
    if previous.is_none_or(|old| &old.tabs[old.active].title != title) {
        let title = wide(title);
        // SAFETY: The fence is owned by this thread, and the title is null-terminated.
        unsafe {
            let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
        }
    }
    repaint(hwnd);
}

fn queue(event: Event) {
    EVENTS.with_borrow_mut(|events| {
        if matches!((&event, events.back()), (Event::Tick, Some(Event::Tick))) {
            return;
        }
        if let Event::Move(hwnd, _) = &event
            && matches!(events.back(), Some(Event::Move(previous, _)) if previous == hwnd)
        {
            events.pop_back();
        }
        events.push_back(event);
    });
}
pub fn next() -> Option<Event> {
    EVENTS.with_borrow_mut(VecDeque::pop_front)
}

pub(super) fn desktop_order_changed(control: HWND) {
    let queued = EVENTS.with_borrow_mut(|events| {
        if events
            .iter()
            .any(|event| matches!(event, Event::DesktopOrder))
        {
            return false;
        }
        events.push_back(Event::DesktopOrder);
        true
    });
    if queued {
        wake(control);
    }
}

pub fn finish_name(popup: HWND, commit: bool) {
    queue(Event::FinishName(popup, commit));
    wake(popup);
}

fn wake(hwnd: HWND) {
    // SAFETY: hwnd belongs to our UI, and this message contains no pointers.
    unsafe {
        let _ = PostMessageW(Some(hwnd), WAKE, WPARAM(0), LPARAM(0));
    }
}

pub fn point(value: LPARAM) -> POINT {
    POINT {
        x: value.0 as i16 as i32,
        y: (value.0 >> 16) as i16 as i32,
    }
}

pub fn local(hwnd: HWND, mut p: POINT) -> POINT {
    // SAFETY: p is writable, and hwnd is a window of this thread.
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
    }
    p
}

pub fn screen(hwnd: HWND, mut point: POINT) -> POINT {
    // SAFETY: The pointer is writable and the window is owned by this UI thread.
    unsafe {
        let _ = ClientToScreen(hwnd, &mut point);
    }
    point
}

pub fn capture(hwnd: HWND) {
    // SAFETY: Called on the thread that owns hwnd in response to a mouse press. Explicit
    // activation lets capture follow the pointer outside a no-activate fence during a drag.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        SetCapture(hwnd);
    }
}

pub fn focus(hwnd: HWND) {
    // SAFETY: This follows an input event in our own window on its owning thread.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
    }
}

pub fn hotkeys(hwnd: HWND, enable: bool) {
    // SAFETY: Registration is scoped to the live controller and changes no system settings.
    unsafe {
        if enable {
            let _ = RegisterHotKey(
                Some(hwnd),
                1,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                u32::from(VK_SPACE.0),
            );
        } else {
            let _ = UnregisterHotKey(Some(hwnd), 1);
        }
    }
}

pub fn release(hwnd: HWND) {
    // SAFETY: Releases capture only if this thread owns it on this window.
    unsafe {
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }
}

pub fn repaint(hwnd: HWND) {
    // SAFETY: hwnd is owned by this thread; None invalidates the whole client area.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub fn send(hwnd: HWND, command: Command) -> bool {
    let mut command = match command {
        Command::Open => [0, 0, 0],
        Command::Create(p) => [1, p.x, p.y],
        Command::Draw => [2, 0, 0],
        Command::Settings => [3, 0, 0],
        Command::Peek => [4, 0, 0],
        Command::ToggleHidden => [5, 0, 0],
        Command::Undo => [6, 0, 0],
        Command::Redo => [7, 0, 0],
        Command::DesktopClick => [8, 0, 0],
        Command::Hide => [9, 0, 0],
        Command::Show => [10, 0, 0],
        Command::SelectFences => [11, 0, 0],
        Command::Quit => [12, 0, 0],
        Command::PrepareUninstall => [13, 0, 0],
    };
    let data = COPYDATASTRUCT {
        dwData: IPC,
        cbData: size_of_val(&command) as u32,
        lpData: command.as_mut_ptr().cast(),
    };
    let mut received = 0;
    // SAFETY: WM_COPYDATA synchronously marshals the sized buffer to the recipient before this
    // call ends. Both data and its payload stay in scope until the send returns.
    let result = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM((&raw const data) as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            2000,
            Some(&mut received),
        )
    };
    result.0 != 0 && received == 1
}

unsafe extern "system" fn control_proc(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match message {
        WM_COPYDATA if lp.0 != 0 => {
            // SAFETY: Win32 supplies a COPYDATASTRUCT for WM_COPYDATA. Copy the checked,
            // fixed-size payload during the callback, then keep only owned integer values.
            let data = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
            if data.dwData != IPC
                || data.cbData as usize != size_of::<[i32; 3]>()
                || data.lpData.is_null()
            {
                return LRESULT(0);
            }
            let [op, x, y] = unsafe { data.lpData.cast::<[i32; 3]>().read_unaligned() };
            let command = match op {
                0 => Command::Open,
                1 => Command::Create(POINT { x, y }),
                2 => Command::Draw,
                3 => Command::Settings,
                4 => Command::Peek,
                5 => Command::ToggleHidden,
                6 => Command::Undo,
                7 => Command::Redo,
                8 => Command::DesktopClick,
                9 => Command::Hide,
                10 => Command::Show,
                11 => Command::SelectFences,
                12 => Command::Quit,
                13 => {
                    UNINSTALL_REQUESTED.set(true);
                    Command::PrepareUninstall
                }
                _ => return LRESULT(0),
            };
            queue(Event::Command(command));
            wake(hwnd);
            return LRESULT(1);
        }
        WM_TIMER => queue(Event::Tick),
        WM_HOTKEY if wp.0 == 1 => queue(Event::Command(Command::Peek)),
        FRAME => queue(Event::Frame),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => queue(Event::Refresh),
        TRAY if matches!(lp.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU) => {
            queue(Event::Tray)
        }
        WM_CLOSE => queue(Event::Close(hwnd)),
        WAKE => {}
        _ if TASKBAR.with(Cell::get) == message => queue(Event::TrayRestart),
        // SAFETY: Forward unhandled messages using the original window procedure arguments.
        _ => return unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
    LRESULT(0)
}

unsafe extern "system" fn surface_proc(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if let Some(result) = super::shell_menu::message(hwnd, message, wp, lp) {
        return result;
    }
    match message {
        WM_PAINT => view::paint(hwnd, |dc, b| {
            // Clone out of the thread-local before invoking GDI.
            if let Some(scene) = scene(hwnd) {
                if scene.layered {
                    if let Err(error) = super::glass::paint(hwnd, b, &scene) {
                        eprintln!("RustyFences: glass foreground: {error}");
                        queue(Event::GlassPaintFailed(hwnd));
                    }
                } else {
                    view::paint_fence(dc, None, None, b, &scene).paint(dc);
                }
            } else {
                view::fill(dc, b, [16, 23, 38]);
                if let Some(area) = DRAW_BOX.get() {
                    view::fill(dc, area, [93, 164, 255]);
                }
            }
        }),
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCCALCSIZE => return LRESULT(0),
        WM_SETCURSOR if lp.0 as u16 == HTCLIENT as u16 => {
            if let Some(scene) = scene(hwnd) {
                let point = local(hwnd, cursor());
                if matches!(
                    scene.hit(view::client(hwnd), point.x, point.y),
                    view::Hit::Resize
                ) {
                    // SAFETY: IDC_SIZENWSE names a shared system cursor, owned by Windows.
                    unsafe {
                        if let Ok(cursor) = LoadCursorW(None, IDC_SIZENWSE) {
                            SetCursor(Some(cursor));
                            return LRESULT(1);
                        }
                    }
                }
            }
            // SAFETY: Defer all other cursor hit targets to the registered class cursor.
            return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
        }
        WM_MOUSEACTIVATE
            if SCENES.with_borrow(|scenes| scenes.contains_key(&(hwnd.0 as isize))) =>
        {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if wp.0 & 0x000c != 0 => queue(Event::ItemPress(
            hwnd,
            point(lp),
            Modifiers {
                ctrl: wp.0 & 0x0008 != 0,
                shift: wp.0 & 0x0004 != 0,
            },
        )),
        WM_LBUTTONDOWN => queue(Event::Press(hwnd, point(lp))),
        WM_MOUSEMOVE => queue(Event::Move(hwnd, point(lp))),
        WM_LBUTTONUP => queue(Event::Release(hwnd, point(lp))),
        WM_LBUTTONDBLCLK => queue(Event::Double(hwnd, point(lp))),
        WM_MOUSEWHEEL if wp.0 & 8 != 0 => queue(Event::Zoom(hwnd, (wp.0 >> 16) as i16)),
        WM_MOUSEWHEEL => queue(Event::Wheel(hwnd, (wp.0 >> 16) as i16)),
        WM_XBUTTONUP => queue(Event::Key(
            hwnd,
            if wp.0 >> 16 == 1 {
                Key::Back
            } else {
                Key::Forward
            },
        )),
        WM_CONTEXTMENU => queue(Event::Context(
            hwnd,
            if lp.0 == -1 { cursor() } else { point(lp) },
        )),
        WM_CAPTURECHANGED | WM_CANCELMODE => queue(Event::Cancel(hwnd)),
        WM_SETFOCUS | WM_KILLFOCUS => queue(Event::Focus(hwnd, message == WM_SETFOCUS)),
        WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => queue(Event::Key(hwnd, Key::Escape)),
        WM_CHAR if wp.0 >= 32 && wp.0 != 127 => queue(Event::Character(hwnd, wp.0 as u16)),
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            // SAFETY: GetKeyState reads the modifier state for this window's message.
            let held = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key.0)) < 0 };
            let key = match (VIRTUAL_KEY(wp.0 as u16), held(VK_CONTROL), held(VK_MENU)) {
                (VK_Z, true, _) => Some(if held(VK_SHIFT) { Key::Redo } else { Key::Undo }),
                (VK_Y, true, _) => Some(Key::Redo),
                (VK_F, true, _) => Some(Key::Filter),
                (VK_A, true, false) => Some(Key::SelectAll),
                (VK_C, true, false) => Some(Key::CopySelection),
                (VK_V, true, false) => Some(Key::PasteReferences),
                (VK_SPACE, true, false) => Some(Key::ToggleSelection),
                (VK_SPACE, false, false) if !held(VK_SHIFT) && lp.0 & (1 << 30) == 0 => {
                    Some(Key::PreviewSelection)
                }
                (VK_RETURN, false, false) => Some(Key::OpenSelection),
                (VK_RETURN, false, true) => Some(Key::Properties),
                (VK_APPS, _, _) => Some(Key::ContextForSelection),
                (VK_F10, false, _) if held(VK_SHIFT) => Some(Key::ContextForSelection),
                (VK_F2, false, false) => Some(Key::Rename),
                (VK_DELETE, false, false) if !held(VK_SHIFT) => Some(Key::RecycleSelection),
                (VK_F6, false, false) => Some(Key::NextFence(held(VK_SHIFT))),
                (VK_TAB, true, _) => Some(Key::Cycle(held(VK_SHIFT))),
                (VK_LEFT, _, true) => Some(Key::Back),
                (VK_RIGHT, _, true) => Some(Key::Forward),
                (VK_UP, _, true) => Some(Key::Up),
                (VK_BACK, false, false) => Some(Key::Backspace),
                (
                    key @ (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR
                    | VK_NEXT),
                    ctrl,
                    false,
                ) => Some(Key::MoveSelection(
                    key,
                    Modifiers {
                        ctrl,
                        shift: held(VK_SHIFT),
                    },
                )),
                _ => None,
            };
            if let Some(key) = key {
                queue(Event::Key(hwnd, key));
            } else if message == WM_SYSKEYDOWN {
                // SAFETY: Unhandled system keys continue through the standard Windows behavior.
                return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
            }
        }
        WM_CLOSE => queue(Event::Close(hwnd)),
        WM_DPICHANGED | WM_DWMCOMPOSITIONCHANGED => queue(Event::Refresh),
        WAKE => {}
        // SAFETY: Forward unhandled messages using the original window procedure arguments.
        _ => return unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
    LRESULT(0)
}

unsafe extern "system" fn backdrop_proc(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_CLOSE => LRESULT(0),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            view::paint(hwnd, |dc, b| view::fill(dc, b, [0, 0, 0]));
            LRESULT(0)
        }
        // SAFETY: Pass the original window procedure arguments through unchanged.
        _ => unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
}

unsafe extern "system" fn guide_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let color = GUIDE_PAINT.with_borrow(|paints| paints.get(&(hwnd.0 as isize)).copied());
            view::paint(hwnd, |dc, b| {
                if let Some(color) = color {
                    view::fill(dc, b, color);
                }
            });
            LRESULT(0)
        }
        // SAFETY: Forward unhandled messages using the original window procedure arguments.
        _ => unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
}

pub fn register(control: &[u16]) -> windows::core::Result<()> {
    // SAFETY: GetModuleHandle supplies our instance and the registered callbacks are static.
    // The string pointers are null-terminated and Win32 copies class names at registration.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let icon = application_icon(GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON))?;
        TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let classes: [(PCWSTR, WNDPROC, WNDCLASS_STYLES, PCWSTR); 6] = [
            (
                PCWSTR(control.as_ptr()),
                Some(control_proc),
                WNDCLASS_STYLES(0),
                IDC_ARROW,
            ),
            (FENCE, Some(surface_proc), CS_DBLCLKS, IDC_ARROW),
            (DRAW, Some(surface_proc), WNDCLASS_STYLES(0), IDC_CROSS),
            (GLASS, Some(backdrop_proc), WNDCLASS_STYLES(0), IDC_ARROW),
            (GUIDE, Some(guide_proc), WNDCLASS_STYLES(0), IDC_ARROW),
            (
                super::rename::CLASS,
                Some(super::rename::popup_proc),
                WNDCLASS_STYLES(0),
                IDC_IBEAM,
            ),
        ];
        for (name, procedure, style, pointer) in classes {
            if RegisterClassW(&WNDCLASSW {
                lpfnWndProc: procedure,
                hInstance: instance.into(),
                lpszClassName: name,
                hIcon: icon,
                hCursor: LoadCursorW(None, pointer)?,
                style,
                ..Default::default()
            }) == 0
            {
                return Err(windows::core::Error::from_thread());
            }
        }
    }
    Ok(())
}

pub fn application_icon(width: i32, height: i32) -> windows::core::Result<HICON> {
    // SAFETY: APP_ICON is a resource identifier encoded as MAKEINTRESOURCEW, not an address.
    // The returned icon is shared by the module and stays valid while it is loaded.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        LoadImageW(
            Some(instance.into()),
            PCWSTR(APP_ICON as *const u16),
            IMAGE_ICON,
            width,
            height,
            LR_SHARED,
        )
        .map(|handle| HICON(handle.0))
    }
}

fn create(class: PCWSTR, style: WINDOW_EX_STYLE, area: Bounds) -> windows::core::Result<HWND> {
    // SAFETY: The class has been registered on this thread, and no application pointer is passed.
    unsafe {
        CreateWindowExW(
            style,
            class,
            w!("RustyFences"),
            WS_POPUP,
            area.x,
            area.y,
            area.width as i32,
            area.height as i32,
            None,
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )
    }
}

pub fn glass_surface(area: Bounds) -> windows::core::Result<HWND> {
    create(
        GLASS,
        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
        area,
    )
}

pub fn composition_surface(area: Bounds) -> windows::core::Result<HWND> {
    create(
        GLASS,
        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
        area,
    )
}

pub fn no_layer(hwnd: HWND) {
    // SAFETY: The caller owns the live foreground window. Repaint after changing its layered style.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_LAYERED.0 as isize;
        let next = style & !bit;
        if next != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            repaint(hwnd);
        }
    }
}

pub fn controller(class: &[u16]) -> windows::core::Result<HWND> {
    create(
        PCWSTR(class.as_ptr()),
        WS_EX_TOOLWINDOW,
        Bounds {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    )
}

pub fn fence(area: Bounds) -> windows::core::Result<HWND> {
    let hwnd = create(
        FENCE,
        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
        area,
    )?;
    let target = drop_target(hwnd);
    // SAFETY: OleInitialize has run on this thread. RegisterDragDrop retains its own COM reference.
    if let Err(error) = unsafe { RegisterDragDrop(hwnd, &target) } {
        destroy(hwnd, false);
        return Err(error);
    }
    Ok(hwnd)
}

pub(super) fn drop_target(hwnd: HWND) -> IDropTarget {
    FenceDrop {
        hwnd,
        supported: Cell::new(false),
    }
    .into()
}

pub fn overlay(area: Bounds) -> windows::core::Result<HWND> {
    let hwnd = create(DRAW, WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, area)?;
    // SAFETY: The overlay belongs to this thread and was created as a layered window.
    unsafe {
        if let Err(error) = SetLayeredWindowAttributes(hwnd, COLORREF(0), 104, LWA_ALPHA) {
            destroy(hwnd, false);
            return Err(error);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(hwnd)
}

#[derive(Default)]
pub(super) struct Guides([Option<Guide>; 2]);

struct Guide {
    hwnd: HWND,
    bounds: Option<Bounds>,
    color: [u8; 3],
}

impl Drop for Guide {
    fn drop(&mut self) {
        GUIDE_PAINT.with_borrow_mut(|paints| paints.remove(&(self.hwnd.0 as isize)));
        destroy(self.hwnd, false);
    }
}

impl Guides {
    pub fn hide(&mut self) {
        self.show([None, None], [0; 3]);
    }

    pub fn show(&mut self, lines: [Option<Bounds>; 2], color: [u8; 3]) {
        for (window, line) in self.0.iter_mut().zip(lines) {
            let Some(bounds) = line else {
                if let Some(guide) = window
                    && guide.bounds.take().is_some()
                {
                    // SAFETY: The guide is a live popup owned by this UI thread.
                    unsafe {
                        let _ = ShowWindow(guide.hwnd, SW_HIDE);
                    }
                }
                continue;
            };
            if window.is_none() {
                let Ok(hwnd) = create(
                    GUIDE,
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOPMOST,
                    bounds,
                ) else {
                    continue;
                };
                // SAFETY: The new window was created above with the layered extended style.
                if unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 190, LWA_ALPHA) }.is_err()
                {
                    destroy(hwnd, false);
                    continue;
                }
                *window = Some(Guide {
                    hwnd,
                    bounds: None,
                    color,
                });
                GUIDE_PAINT.with_borrow_mut(|paints| paints.insert(hwnd.0 as isize, color));
            }
            let guide = window.as_mut().expect("guide window");
            if guide.color != color {
                guide.color = color;
                GUIDE_PAINT.with_borrow_mut(|paints| paints.insert(guide.hwnd.0 as isize, color));
                repaint(guide.hwnd);
            }
            if guide.bounds == Some(bounds) {
                continue;
            }
            guide.bounds = Some(bounds);
            // SAFETY: This popup belongs to this UI thread, takes no input and can appear
            // above the dragged fence without taking activation from its owner.
            unsafe {
                let _ = SetWindowPos(
                    guide.hwnd,
                    Some(HWND_TOPMOST),
                    bounds.x,
                    bounds.y,
                    bounds.width as i32,
                    bounds.height as i32,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }
}

pub fn destroy(hwnd: HWND, fence: bool) {
    if fence {
        super::glass::discard_bitmap(hwnd);
    }
    // SAFETY: Our UI thread created these windows and revokes OLE before destroying each fence.
    unsafe {
        if fence {
            let _ = RevokeDragDrop(hwnd);
        }
        let _ = DestroyWindow(hwnd);
    }
    SCENES.with_borrow_mut(|scenes| {
        scenes.remove(&(hwnd.0 as isize));
    });
}

pub fn tray(hwnd: HWND, add: bool) {
    // SAFETY: The icon is a shared stock resource. The NOTIFYICONDATA stays alive for the shell call.
    unsafe {
        let mut args = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: if add {
                application_icon(GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON))
                    .unwrap_or_default()
            } else {
                HICON::default()
            },
            ..Default::default()
        };
        let title = wide("RustyFences");
        args.szTip[..title.len()].copy_from_slice(&title);
        let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &args);
    }
}

fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: 15,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

#[implement(IDropTarget)]
struct FenceDrop {
    hwnd: HWND,
    supported: Cell<bool>,
}

impl FenceDrop_Impl {
    fn feedback(
        &self,
        mode: Option<&DropMode>,
        keys: MODIFIERKEYS_FLAGS,
        available: DROPEFFECT,
    ) -> DROPEFFECT {
        let offers = |effect: DROPEFFECT| available.0 & effect.0 != 0;
        match mode.filter(|_| self.supported.get()) {
            Some(DropMode::Reference) if offers(DROPEFFECT_LINK) => DROPEFFECT_LINK,
            Some(DropMode::Portal { allow_move, .. }) if keys.contains(MK_SHIFT) => {
                if *allow_move && offers(DROPEFFECT_MOVE) {
                    DROPEFFECT_MOVE
                } else if *allow_move && INTERNAL_DRAG.get() && offers(DROPEFFECT_COPY) {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                }
            }
            Some(_) if offers(DROPEFFECT_COPY) => DROPEFFECT_COPY,
            _ => DROPEFFECT_NONE,
        }
    }

    fn update_feedback(&self, point: &POINTL, keys: MODIFIERKEYS_FLAGS, effect: *mut DROPEFFECT) {
        // SAFETY: The IDropTarget caller supplies its writable in/out pointer for this callback.
        if let Some(effect) = unsafe { effect.as_mut() } {
            let tab = self.tab(point);
            *effect = self.feedback(tab.as_ref().map(|(_, mode)| mode), keys, *effect);
        }
    }

    fn tab(&self, point: &POINTL) -> Option<(String, DropMode)> {
        let point = local(
            self.hwnd,
            POINT {
                x: point.x,
                y: point.y,
            },
        );
        scene(self.hwnd)?
            .drop_tab(view::client(self.hwnd), point.x, point.y)
            .map(|(tab, mode)| (tab.to_owned(), mode.clone()))
    }
}

impl IDropTarget_Impl for FenceDrop_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: The source COM interface is borrowed for this callback and FORMATETC is valid.
        self.supported.set(
            data.as_ref()
                .is_some_and(|data| unsafe { data.QueryGetData(&format()).is_ok() }),
        );
        self.update_feedback(point, keys, effect);
        Ok(())
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.update_feedback(point, keys, effect);
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.supported.set(false);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: OLE supplies a writable pointer for this Drop call. Clear it before
        // reading source data, which can fail or trigger callbacks.
        let Some(effect) = (unsafe { effect.as_mut() }) else {
            self.supported.set(false);
            return Ok(());
        };
        let tab = self.tab(point);
        let feedback = self.feedback(tab.as_ref().map(|(_, mode)| mode), keys, *effect);
        *effect = DROPEFFECT_NONE;
        self.supported.set(false);
        if feedback == DROPEFFECT_NONE {
            return Ok(());
        }
        let data = data
            .as_ref()
            .ok_or(windows::core::Error::from_hresult(E_POINTER))?;
        let paths = file_paths(data)?;
        if !paths.is_empty() {
            let origin = if keys.contains(MK_CONTROL) {
                None
            } else {
                DRAG_ORIGIN.with_borrow(Clone::clone)
            };
            match (origin, tab) {
                (_, Some((id, DropMode::Portal { folder, .. }))) => {
                    let operation = if keys.contains(MK_SHIFT) {
                        // The portal owns the move. Never ask the source to delete its original.
                        acknowledge_target_move(data);
                        Operation::Move
                    } else {
                        *effect = DROPEFFECT_COPY;
                        Operation::Copy
                    };
                    queue(Event::PortalDrop {
                        id,
                        folder,
                        items: paths,
                        operation,
                    });
                }
                (Some(source), Some((target, DropMode::Reference))) if source != target => {
                    *effect = feedback;
                    queue(Event::MoveDrop(source, target, paths))
                }
                (Some(_), _) => {}
                (_, tab) => {
                    *effect = feedback;
                    queue(Event::Drop(self.hwnd, tab.map(|(target, _)| target), paths));
                }
            }
            wake(self.hwnd);
        }
        Ok(())
    }
}

fn acknowledge_target_move(data: &IDataObject) {
    // SAFETY: The clipboard format name is static. A locked HGLOBAL provides a writable DWORD.
    // SetData with fRelease=false leaves ownership here, including when the source rejects it.
    unsafe {
        let Ok(cf_format) = u16::try_from(RegisterClipboardFormatW(w!("Performed DropEffect")))
        else {
            return;
        };
        if cf_format == 0 {
            return;
        }
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, size_of::<u32>()) else {
            return;
        };
        let mut medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            ..Default::default()
        };
        medium.u.hGlobal = memory;
        let value = GlobalLock(memory).cast::<u32>();
        if !value.is_null() {
            value.write(DROPEFFECT_NONE.0);
            let _ = GlobalUnlock(memory);
            let _ = data.SetData(
                &FORMATETC {
                    cfFormat: cf_format,
                    ..format()
                },
                &medium,
                false,
            );
        }
        ReleaseStgMedium(&mut medium);
    }
}

pub(super) fn file_paths(data: &IDataObject) -> windows::core::Result<Vec<PathBuf>> {
    // SAFETY: GetData returns an owned medium for CF_HDROP. Query only the checked HGLOBAL
    // variant, give DragQueryFileW a sized buffer, and release the medium exactly once.
    unsafe {
        let mut medium = data.GetData(&format())?;
        let mut paths = Vec::new();
        if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            let drop = HDROP(medium.u.hGlobal.0);
            for index in 0..DragQueryFileW(drop, u32::MAX, None).min(10_000) {
                let length = DragQueryFileW(drop, index, None);
                if length == 0 || length > 32_767 {
                    continue;
                }
                let mut path = vec![0u16; length as usize + 1];
                let copied = DragQueryFileW(drop, index, Some(&mut path));
                if copied != 0 {
                    paths.push(PathBuf::from(OsString::from_wide(&path[..copied as usize])));
                }
            }
        }
        ReleaseStgMedium(&mut medium);
        Ok(paths)
    }
}

pub fn clipboard_files() -> Vec<PathBuf> {
    // SAFETY: The fence UI thread initialized OLE, and the returned interface owns its reference.
    let data = unsafe { OleGetClipboard() };
    data.and_then(|data| file_paths(&data)).unwrap_or_default()
}

pub fn shell_file_data(paths: &[PathBuf]) -> windows::core::Result<Option<IDataObject>> {
    // SAFETY: The UI thread initialized OLE. Each parsed PIDL is kept until the shell has built
    // the item array and then freed with the COM allocator.
    unsafe {
        let ids: Vec<_> = paths
            .iter()
            .filter_map(|path| {
                let path = wide(path);
                let mut id = std::ptr::null_mut();
                let result = SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut id, 0, None);
                if result.is_err() {
                    windows::Win32::System::Com::CoTaskMemFree(Some(id.cast()));
                    return None;
                }
                (!id.is_null()).then_some(id.cast_const())
            })
            .collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let items = SHCreateShellItemArrayFromIDLists(&ids);
        for id in ids {
            windows::Win32::System::Com::CoTaskMemFree(Some(id.cast_mut().cast()));
        }
        items?.BindToHandler(None, &BHID_DataObject).map(Some)
    }
}

pub fn copy_files(paths: &[PathBuf]) -> windows::core::Result<()> {
    let Some(data) = shell_file_data(paths)? else {
        return Ok(());
    };
    // SAFETY: The current thread initialized OLE and the shell data object is live for both calls.
    unsafe {
        OleSetClipboard(&data)?;
        OleFlushClipboard()
    }
}

#[implement(IDropSource)]
struct FileDrag;

impl IDropSource_Impl for FileDrag_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> windows::core::HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if !keys.contains(MK_LBUTTON) {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> windows::core::HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

pub fn drag_files(data: &IDataObject, origin: Option<String>) -> windows::core::Result<()> {
    let source: IDropSource = FileDrag.into();
    let mut effect = DROPEFFECT_NONE;
    DRAG_ORIGIN.set(origin);
    INTERNAL_DRAG.set(true);
    // SAFETY: Called after a pointer press on the OLE-initialized UI thread. The interfaces and
    // writable result remain live throughout this synchronous copy-or-link operation.
    let result = unsafe {
        DoDragDrop(
            data,
            &source,
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut effect,
        )
    };
    DRAG_ORIGIN.set(None);
    INTERNAL_DRAG.set(false);
    result.ok()
}

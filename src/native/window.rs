use super::system::{cursor, wide};
use super::view::{self, Scene};
use rustyfences::layout::Bounds;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Ref, implement, w};

const TRAY: u32 = WM_APP + 1;
const WAKE: u32 = WM_APP + 2;
const IPC: usize = 0x5246_454e;
const APP_ICON: usize = 1;
const FENCE: PCWSTR = w!("RustyFences.Fence");
const DRAW: PCWSTR = w!("RustyFences.Draw");
const GLASS: PCWSTR = w!("RustyFences.GlassBackdrop");

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Open,
    Create(POINT),
    Draw,
    Settings,
}

pub enum Event {
    Command(Command),
    Tick,
    Tray,
    TrayRestart,
    Close(HWND),
    Press(HWND, POINT),
    Release(HWND, POINT),
    Move(HWND, POINT),
    Double(HWND, POINT),
    Context(HWND, POINT),
    Wheel(HWND, i16),
    Cancel(HWND),
    Drop(HWND, Vec<PathBuf>),
    Refresh,
    GlassPaintFailed(HWND),
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    pub static SCENES: RefCell<HashMap<isize, Rc<Scene>>> = RefCell::new(HashMap::new());
    pub static DRAW_BOX: Cell<Option<Bounds>> = const { Cell::new(None) };
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
}

pub fn scene(hwnd: HWND) -> Option<Rc<Scene>> {
    SCENES.with_borrow(|scenes| scenes.get(&(hwnd.0 as isize)).cloned())
}

fn queue(event: Event) {
    EVENTS.with_borrow_mut(|events| {
        if matches!((&event, events.back()), (Event::Tick, Some(Event::Tick))) {
            return;
        }
        events.push_back(event);
    });
}
pub fn next() -> Option<Event> {
    EVENTS.with_borrow_mut(VecDeque::pop_front)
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

pub fn capture(hwnd: HWND) {
    // SAFETY: Called on the thread that owns hwnd in response to a mouse press. Explicit
    // activation lets capture follow the pointer outside a no-activate fence during a drag.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        SetCapture(hwnd);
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
                _ => return LRESULT(0),
            };
            queue(Event::Command(command));
            wake(hwnd);
            return LRESULT(1);
        }
        WM_TIMER => queue(Event::Tick),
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
                    view::paint_fence(dc, b, &scene);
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
        WM_MOUSEACTIVATE
            if SCENES.with_borrow(|scenes| scenes.contains_key(&(hwnd.0 as isize))) =>
        {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        WM_LBUTTONDOWN => queue(Event::Press(hwnd, point(lp))),
        WM_MOUSEMOVE => queue(Event::Move(hwnd, point(lp))),
        WM_LBUTTONUP => queue(Event::Release(hwnd, point(lp))),
        WM_LBUTTONDBLCLK => queue(Event::Double(hwnd, point(lp))),
        WM_MOUSEWHEEL => queue(Event::Wheel(hwnd, (wp.0 >> 16) as i16)),
        WM_CONTEXTMENU => queue(Event::Context(
            hwnd,
            if lp.0 == -1 { cursor() } else { point(lp) },
        )),
        WM_CAPTURECHANGED | WM_CANCELMODE => queue(Event::Cancel(hwnd)),
        WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => queue(Event::Cancel(hwnd)),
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

pub fn register(control: &[u16]) -> windows::core::Result<()> {
    // SAFETY: GetModuleHandle supplies our instance and the registered callbacks are static.
    // The string pointers are null-terminated and Win32 copies class names at registration.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let icon = application_icon(GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON))?;
        TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let classes: [(PCWSTR, WNDPROC, WNDCLASS_STYLES, PCWSTR); 4] = [
            (
                PCWSTR(control.as_ptr()),
                Some(control_proc),
                WNDCLASS_STYLES(0),
                IDC_ARROW,
            ),
            (FENCE, Some(surface_proc), CS_DBLCLKS, IDC_ARROW),
            (DRAW, Some(surface_proc), WNDCLASS_STYLES(0), IDC_CROSS),
            (GLASS, Some(backdrop_proc), WNDCLASS_STYLES(0), IDC_ARROW),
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
    let target: IDropTarget = FenceDrop {
        hwnd,
        supported: Cell::new(false),
    }
    .into();
    // SAFETY: OleInitialize has run on this thread. RegisterDragDrop retains its own COM reference.
    if let Err(error) = unsafe { RegisterDragDrop(hwnd, &target) } {
        destroy(hwnd, false);
        return Err(error);
    }
    Ok(hwnd)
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

pub enum Row<T> {
    Item(String, T),
    Checked(String, bool, T),
    Group(String, Vec<Self>),
    Separator,
}

impl<T> Row<T> {
    pub fn item(label: impl Into<String>, action: T) -> Self {
        Self::Item(label.into(), action)
    }
    pub fn group(label: impl Into<String>, rows: Vec<Self>) -> Self {
        Self::Group(label.into(), rows)
    }
}

pub fn menu<T>(owner: HWND, p: POINT, rows: Vec<Row<T>>) -> Option<T> {
    fn build<T>(rows: Vec<Row<T>>, actions: &mut Vec<Option<T>>) -> windows::core::Result<HMENU> {
        // SAFETY: Menu handles are created and used on this UI thread. AppendMenuW copies its
        // strings and takes ownership of an attached submenu, released with DestroyMenu.
        unsafe {
            let menu = CreatePopupMenu()?;
            let result = (|| {
                for row in rows {
                    let (label, action, flags) = match row {
                        Row::Item(label, action) => (label, action, MF_STRING),
                        Row::Checked(label, on, action) => (
                            label,
                            action,
                            MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED },
                        ),
                        Row::Separator => {
                            AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
                            continue;
                        }
                        Row::Group(label, children) => {
                            let child = build(children, actions)?;
                            if let Err(error) = AppendMenuW(
                                menu,
                                MF_POPUP,
                                child.0 as usize,
                                PCWSTR(wide(label).as_ptr()),
                            ) {
                                let _ = DestroyMenu(child);
                                return Err(error);
                            }
                            continue;
                        }
                    };
                    actions.push(Some(action));
                    AppendMenuW(menu, flags, actions.len(), PCWSTR(wide(label).as_ptr()))?;
                }
                Ok(())
            })();
            if result.is_err() {
                let _ = DestroyMenu(menu);
            }
            result.map(|()| menu)
        }
    }
    let mut actions = Vec::new();
    let menu = build(rows, &mut actions).ok()?;
    // SAFETY: The menu is live until TrackPopupMenu returns and is destroyed exactly once.
    let selected = unsafe {
        let _ = SetForegroundWindow(owner);
        let selected = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            None,
            owner,
            None,
        )
        .0;
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        selected
    };
    actions.get_mut((selected as usize).wrapping_sub(1))?.take()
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
    fn set_effect(&self, effect: *mut DROPEFFECT, ok: bool) -> bool {
        if effect.is_null() {
            return false;
        }
        // SAFETY: IDropTarget supplies a valid in/out effect pointer for this callback.
        unsafe {
            let available = *effect;
            *effect = if !ok {
                DROPEFFECT_NONE
            } else if available.0 & DROPEFFECT_LINK.0 != 0 {
                DROPEFFECT_LINK
            } else {
                DROPEFFECT(available.0 & DROPEFFECT_COPY.0)
            };
            *effect != DROPEFFECT_NONE
        }
    }

    fn enabled(&self) -> bool {
        SCENES.with_borrow(|scenes| {
            scenes
                .get(&(self.hwnd.0 as isize))
                .is_some_and(|scene| !scene.folder && scene.compact.is_none())
        })
    }
}

impl IDropTarget_Impl for FenceDrop_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: The source COM interface is borrowed for this callback and FORMATETC is valid.
        self.supported.set(
            data.as_ref()
                .is_some_and(|data| unsafe { data.QueryGetData(&format()).is_ok() }),
        );
        self.set_effect(effect, self.supported.get() && self.enabled());
        Ok(())
    }

    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.set_effect(effect, self.supported.get() && self.enabled());
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.supported.set(false);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let supported = self.supported.replace(false);
        if !self.set_effect(effect, supported && self.enabled()) {
            return Ok(());
        }
        // SAFETY: GetData returns an owned medium for CF_HDROP; only its HGLOBAL variant is read
        // after checking the type. DragQueryFileW writes to each length-checked buffer.
        let paths = unsafe {
            let mut medium = data
                .as_ref()
                .ok_or(windows::core::Error::from_hresult(E_POINTER))?
                .GetData(&format())?;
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
                    paths.push(PathBuf::from(OsString::from_wide(&path[..copied as usize])));
                }
            }
            ReleaseStgMedium(&mut medium);
            paths
        };
        if paths.is_empty() {
            self.set_effect(effect, false);
        } else {
            queue(Event::Drop(self.hwnd, paths));
            wake(self.hwnd);
        }
        Ok(())
    }
}

pub fn rename(owner: HWND, current: &str) -> Option<String> {
    const DWLP_USER: WINDOW_LONG_PTR_INDEX =
        WINDOW_LONG_PTR_INDEX((size_of::<LRESULT>() + size_of::<DLGPROC>()) as i32);
    fn string(buffer: &mut Vec<u16>, value: &str) {
        buffer.extend(wide(value));
    }
    let mut template = vec![0x00c0, 0x80c8, 0, 0, 3, 0, 0, 212, 52, 0, 0];
    string(&mut template, "Rename fence");
    template.push(9);
    string(&mut template, "Segoe UI");
    for (style, x, y, width, id, class, label) in [
        (0x5081_0080u32, 7, 7, 198, 100, 0x81, ""),
        (0x5001_0001, 98, 29, 51, 1, 0x80, "OK"),
        (0x5001_0000, 154, 29, 51, 2, 0x80, "Cancel"),
    ] {
        if template.len() % 2 != 0 {
            template.push(0);
        }
        template.extend([
            style as u16,
            (style >> 16) as u16,
            0,
            0,
            x,
            y,
            width,
            14,
            id,
            0xffff,
            class,
        ]);
        string(&mut template, label);
        template.push(0);
    }
    // Vec<u32> guarantees the DWORD alignment required by DialogBoxIndirectParamW.
    let aligned: Vec<u32> = template
        .chunks(2)
        .map(|w| w[0] as u32 | ((w.get(1).copied().unwrap_or(0) as u32) << 16))
        .collect();
    let mut value = current.to_owned();

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
        // SAFETY: This synchronous dialog retains the pointer to its caller's String only
        // until EndDialog; all string buffers used by the controls are valid UTF-16.
        unsafe {
            match msg {
                WM_INITDIALOG => {
                    SetWindowLongPtrW(hwnd, DWLP_USER, lp.0);
                    let value = &*(lp.0 as *const String);
                    let text = wide(value);
                    let _ = SetDlgItemTextW(hwnd, 100, PCWSTR(text.as_ptr()));
                    if let Ok(edit) = GetDlgItem(Some(hwnd), 100) {
                        let _ = SetFocus(Some(edit));
                        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    }
                    0
                }
                WM_COMMAND if wp.0 as u16 == 1 => {
                    let mut text = [0u16; 256];
                    let len = GetDlgItemTextW(hwnd, 100, &mut text) as usize;
                    let name = String::from_utf16_lossy(&text[..len]);
                    if !name.trim().is_empty() {
                        let value = &mut *(GetWindowLongPtrW(hwnd, DWLP_USER) as *mut String);
                        *value = name.trim().to_owned();
                        let _ = EndDialog(hwnd, 1);
                    }
                    1
                }
                WM_CLOSE | WM_COMMAND if msg == WM_CLOSE || wp.0 as u16 == 2 => {
                    let _ = EndDialog(hwnd, 0);
                    1
                }
                _ => 0,
            }
        }
    }
    // SAFETY: The aligned Win32 template and writable result stay alive throughout the modal call.
    let result = unsafe {
        DialogBoxIndirectParamW(
            Some(GetModuleHandleW(None).ok()?.into()),
            aligned.as_ptr().cast(),
            Some(owner),
            Some(proc),
            LPARAM((&raw mut value) as isize),
        )
    };
    (result == 1).then_some(value)
}

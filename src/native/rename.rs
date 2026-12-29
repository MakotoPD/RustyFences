use super::{system, view::Scene, window};
use rustyfences::layout::Bounds;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_LIMITTEXT, EM_SETMARGINS, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub const CLASS: PCWSTR = w!("RustyFences.TitleEditor");

struct Palette {
    brush: HBRUSH,
    text: COLORREF,
    background: COLORREF,
}

pub struct Editor {
    pub owner: HWND,
    pub tab: String,
    pub popup: HWND,
    edit: HWND,
    font: HFONT,
    palette: Box<Palette>,
}

impl Editor {
    pub fn open(owner: HWND, shown: Bounds, scene: &Scene) -> windows::core::Result<Self> {
        let caption = scene.title_caption(shown.width);
        let padding = system::px(4, scene.dpi) as i32;
        let height = system::px(26, scene.dpi) as i32;
        let width = (caption.width as i32 + padding * 2).max(1);
        let left = shown.x + caption.x - padding;
        let top = shown.y + (caption.height as i32 - height) / 2;
        let active = &scene.tabs[scene.active];
        let title = system::wide(&active.title);
        let face = system::wide(&scene.title_look().font);
        let bg = system::color(scene.body_color());
        // SAFETY: Both window classes are registered, both strings are terminated, and the
        // boxed palette and GDI resources remain live until the owned popup is destroyed.
        unsafe {
            let instance = Some(GetModuleHandleW(None)?.into());
            let popup = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                w!("Fence name"),
                WS_POPUP | WS_BORDER,
                left,
                top,
                width,
                height,
                Some(owner),
                None,
                instance,
                None,
            )?;
            let mut editor = Self {
                owner,
                tab: active.id.clone(),
                popup,
                edit: HWND::default(),
                font: HFONT::default(),
                palette: Box::new(Palette {
                    brush: CreateSolidBrush(bg),
                    text: system::color(scene.title_ink()),
                    background: bg,
                }),
            };
            SetWindowLongPtrW(
                popup,
                GWLP_USERDATA,
                (&*editor.palette as *const Palette) as isize,
            );
            let mut client = RECT::default();
            GetClientRect(popup, &mut client)?;
            let font_height = scene.title_look().text_px(14, scene.dpi) as i32;
            let extra = (client.bottom - font_height - system::px(3, scene.dpi) as i32).max(0);
            editor.edit = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("EDIT"),
                PCWSTR(title.as_ptr()),
                WS_CHILD
                    | WS_VISIBLE
                    | WINDOW_STYLE(
                        (ES_AUTOHSCROLL
                            | if scene.tab_look.is_some() {
                                ES_CENTER
                            } else {
                                ES_LEFT
                            }) as u32,
                    ),
                0,
                extra / 2,
                client.right,
                client.bottom - extra / 2,
                Some(popup),
                None,
                instance,
                None,
            )?;
            editor.font = CreateFontW(
                -font_height,
                0,
                0,
                0,
                if scene.tab_look.is_some() { 400 } else { 600 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                DEFAULT_PITCH.0.into(),
                PCWSTR(face.as_ptr()),
            );
            if !editor.font.is_invalid() {
                SendMessageW(
                    editor.edit,
                    WM_SETFONT,
                    Some(WPARAM(editor.font.0 as usize)),
                    None,
                );
            }
            if !SetWindowSubclass(editor.edit, Some(edit_proc), 1, popup.0 as usize).as_bool() {
                return Err(windows::core::Error::from_thread());
            }
            SendMessageW(editor.edit, EM_LIMITTEXT, Some(WPARAM(255)), None);
            SendMessageW(
                editor.edit,
                EM_SETMARGINS,
                Some(WPARAM(3)),
                Some(LPARAM(padding as isize)),
            );
            let _ = ShowWindow(popup, SW_SHOW);
            let _ = SetForegroundWindow(popup);
            let _ = SetFocus(Some(editor.edit));
            SendMessageW(editor.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            Ok(editor)
        }
    }

    pub fn text(&self) -> String {
        let mut text = [0; 256];
        // SAFETY: The editor is still owned by this thread, and the destination is writable.
        let len = unsafe { GetWindowTextW(self.edit, &mut text) } as usize;
        String::from_utf16_lossy(&text[..len]).trim().to_owned()
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        // SAFETY: The popup owns its edit child. Destroy it before freeing the font and palette.
        unsafe {
            let _ = DestroyWindow(self.popup);
            let _ = DeleteObject(self.font.into());
            let _ = DeleteObject(self.palette.brush.into());
        }
    }
}

/// # Safety
/// Called by Win32 with this class's window and the arguments for the given message.
pub unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA is zero until Editor installs its live boxed palette. WM_CTLCOLOR
    // supplies the child's DC, and WM_ERASEBKGND supplies the popup's DC.
    unsafe {
        let palette = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Palette).as_ref();
        match (msg, palette) {
            (WM_CTLCOLOREDIT, Some(palette)) => {
                let dc = HDC(wp.0 as *mut _);
                SetTextColor(dc, palette.text);
                SetBkColor(dc, palette.background);
                LRESULT(palette.brush.0 as isize)
            }
            (WM_ERASEBKGND, Some(palette)) => {
                let mut rect = RECT::default();
                if GetClientRect(hwnd, &mut rect).is_ok() {
                    FillRect(HDC(wp.0 as *mut _), &rect, palette.brush);
                }
                LRESULT(1)
            }
            (WM_CLOSE, _) => {
                window::finish_name(hwnd, false);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    popup: usize,
) -> LRESULT {
    let popup = HWND(popup as *mut _);
    match (msg, wp.0 as u32) {
        (WM_KEYDOWN, key)
            if [VK_RETURN, VK_TAB, VK_ESCAPE]
                .iter()
                .any(|vk| u32::from(vk.0) == key) =>
        {
            window::finish_name(popup, key != u32::from(VK_ESCAPE.0));
            return LRESULT(0);
        }
        (WM_CHAR, 9 | 13 | 27) => return LRESULT(0),
        (WM_KILLFOCUS, _) => window::finish_name(popup, true),
        _ => {}
    }
    // SAFETY: Unhandled messages continue through this edit control's current subclass chain.
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

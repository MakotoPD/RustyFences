//! Presents Windows' own file actions on request. The fence menu remains an add-on menu.

use super::{system, window};
use std::cell::RefCell;
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::{Common::ITEMIDLIST, *};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCSTR, PCWSTR};

thread_local! {
    static HANDLER: RefCell<Option<(HWND, IContextMenu)>> = const { RefCell::new(None) };
}

const FIRST_COMMAND: u32 = 1;
const LAST_COMMAND: u32 = 0x7fff;

struct ItemId(*const ITEMIDLIST);

impl Drop for ItemId {
    fn drop(&mut self) {
        // SAFETY: Each ID was allocated by SHParseDisplayName and is freed exactly once.
        unsafe { ILFree(Some(self.0)) };
    }
}

struct Popup(HMENU);

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: This popup owns its native menu handle and all attached submenus.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

fn bind(paths: &[PathBuf]) -> windows::core::Result<IContextMenu> {
    let items = paths
        .iter()
        .map(|path| {
            let name = system::wide(path);
            let mut item = std::ptr::null_mut();
            // SAFETY: The caller's COM apartment is initialized. The name and output pointer
            // are valid during SHParseDisplayName.
            unsafe {
                SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut item, 0, None)?;
            }
            Ok(ItemId(item))
        })
        .collect::<windows::core::Result<Vec<_>>>()?;
    let pointers: Vec<_> = items.iter().map(|item| item.0).collect();
    // SAFETY: The initialized list is copied by the Shell before it returns.
    unsafe {
        let array = SHCreateShellItemArrayFromIDLists(&pointers)?;
        array.BindToHandler(None, &BHID_SFUIObject)
    }
}

pub(super) fn open(owner: HWND, point: POINT, paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    show(owner, point, paths)
        .map_err(|error| format!("Windows could not open a file menu for this selection. {error}"))
}

fn show(owner: HWND, point: POINT, paths: &[PathBuf]) -> windows::core::Result<()> {
    let handler = bind(paths)?;
    // SAFETY: Creates a menu owned by this UI thread and wrapped for destruction.
    let menu = Popup(unsafe { CreatePopupMenu()? });
    // SAFETY: The COM handler and native menu are alive and the assigned IDs are nonzero.
    let count =
        unsafe { handler.QueryContextMenu(menu.0, 0, FIRST_COMMAND, LAST_COMMAND, CMF_NORMAL) };
    count.ok()?;
    HANDLER.with_borrow_mut(|slot| *slot = Some((owner, handler.clone())));
    window::focus(owner);
    // SAFETY: TrackPopupMenu owns the synchronous menu loop. The live owner forwards menu
    // messages to the associated COM handler, which remains alive until the loop returns.
    let command = unsafe {
        TrackPopupMenuEx(
            menu.0,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            point.x,
            point.y,
            owner,
            None,
        )
    }
    .0 as u32;
    HANDLER.with_borrow_mut(|slot| {
        slot.take();
    });
    // SAFETY: The no-op message finishes Win32's foreground menu dismissal sequence.
    unsafe {
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
    }
    let end = FIRST_COMMAND + (count.0 as u32 & 0xFFFF);
    if (FIRST_COMMAND..end).contains(&command) && command <= LAST_COMMAND {
        let invoke = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd: owner,
            lpVerb: PCSTR((command - FIRST_COMMAND) as usize as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: An integer verb is the Shell's documented ordinal form. InvokeCommand
        // reads this struct synchronously while the menu and its handler are still alive.
        unsafe {
            handler.InvokeCommand(&invoke)?;
        }
    }
    Ok(())
}

pub(super) fn message(owner: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if !matches!(
        message,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) {
        return None;
    }
    let handler = HANDLER.with_borrow(|slot| {
        slot.as_ref()
            .filter(|(hwnd, _)| *hwnd == owner)
            .map(|(_, handler)| handler.clone())
    })?;
    let mut result = LRESULT(0);
    // SAFETY: Win32 supplies the message parameters during the live popup loop. Retaining
    // the handler outside the TLS borrow also permits COM to send a reentrant message.
    unsafe {
        if let Ok(advanced) = handler.cast::<IContextMenu3>() {
            advanced
                .HandleMenuMsg2(message, wp, lp, Some(&mut result))
                .ok()?;
        } else if message != WM_MENUCHAR {
            handler
                .cast::<IContextMenu2>()
                .ok()?
                .HandleMenuMsg(message, wp, lp)
                .ok()?;
            if matches!(message, WM_DRAWITEM | WM_MEASUREITEM) {
                result = LRESULT(1);
            }
        } else {
            return None;
        }
    }
    Some(result)
}

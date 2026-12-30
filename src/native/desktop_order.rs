use std::cell::Cell;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_REORDER, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, GetDesktopWindow, OBJID_CLIENT, OBJID_WINDOW,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

thread_local! {
    static CONTROLLER: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
}

pub(super) struct Watch([HWINEVENTHOOK; 3]);

impl Watch {
    pub(super) fn start(controller: HWND) -> Self {
        CONTROLLER.set(controller);
        let ranges = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER),
        ];
        // SAFETY: The launcher pumps messages on this thread. Out-of-context callbacks run here,
        // and the guard unregisters them before the controller is destroyed. Null hooks leave
        // the periodic desktop check available.
        Self(ranges.map(|(first, last)| unsafe {
            SetWinEventHook(
                first,
                last,
                None,
                Some(on_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        }))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        CONTROLLER.set(HWND(std::ptr::null_mut()));
        for hook in self.0.into_iter().filter(|hook| !hook.is_invalid()) {
            // SAFETY: These hooks were registered by this same UI thread and are owned by the guard.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
    }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if hwnd.is_invalid() || child != 0 {
        return;
    }
    let relevant = if event == EVENT_OBJECT_REORDER {
        // SAFETY: GetDesktopWindow only reads the root handle on this thread's desktop.
        (object == OBJID_CLIENT.0 || object == OBJID_WINDOW.0)
            && hwnd == unsafe { GetDesktopWindow() }
    } else {
        object == OBJID_WINDOW.0
    };
    let controller = CONTROLLER.get();
    if relevant && !controller.is_invalid() {
        // Leave the actual window operations to the existing event loop.
        super::window::desktop_order_changed(controller);
    }
}

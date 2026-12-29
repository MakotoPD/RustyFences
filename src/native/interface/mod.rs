mod find;
mod glass_preview;
mod menu;
mod settings;
mod surface;
mod welcome;

pub(super) use find::Field;
#[cfg(test)]
pub(crate) use menu::test_cascade;
pub(super) use settings::{FenceOptions, SettingsEvent, SettingsResult, SettingsTool};
pub(super) use welcome::Start;

use super::system::Look;
use gpui::{App, QuitMode};
use rustyfences::layout::Appearance;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;

enum Request {
    Find {
        look: Look,
        mode: find::Mode,
        reply: mpsc::Sender<find::Choice>,
    },
    Menu {
        rows: Vec<menu::Entry>,
        look: Look,
        point: POINT,
        glass: bool,
        invocation: menu::Invocation,
        reply: mpsc::Sender<usize>,
    },
    Settings {
        appearance: Appearance,
        host: Look,
        available: bool,
        fences: Vec<FenceOptions>,
        current: Option<String>,
        reply: mpsc::Sender<SettingsEvent>,
    },
    Welcome {
        host: Look,
        reply: mpsc::Sender<SettingsEvent>,
    },
}

fn serve(app: &mut App, request: Request) {
    match request {
        Request::Find { look, mode, reply } => find::show(app, look, mode, reply),
        Request::Menu {
            rows,
            look,
            point,
            glass,
            invocation,
            reply,
        } => menu::show(app, rows, look, point, glass, invocation, reply),
        Request::Settings {
            appearance,
            host,
            available,
            fences,
            current,
            reply,
        } => settings::show(app, appearance, host, available, fences, current, reply),
        Request::Welcome { host, reply } => welcome::show(
            app,
            host,
            Appearance::default(),
            welcome::Launch::FirstRun(reply),
        ),
    }
}

pub fn welcome(host: Look, reply: mpsc::Sender<SettingsEvent>) -> bool {
    sender().is_some_and(|sender| {
        sender
            .send_blocking(Request::Welcome { host, reply })
            .is_ok()
    })
}

pub fn text(
    look: &Look,
    title: &'static str,
    initial: String,
    hint: &'static str,
    multiline: bool,
) -> Option<String> {
    match request(|reply| Request::Find {
        look: look.clone(),
        mode: find::Mode::Text {
            title,
            initial,
            hint,
            multiline,
        },
        reply,
    })? {
        find::Choice::Text(text) => Some(text),
        _ => None,
    }
}

pub fn find(look: &Look, paths: Vec<std::path::PathBuf>) -> Option<std::path::PathBuf> {
    match request(|reply| Request::Find {
        look: look.clone(),
        mode: find::Mode::Search(paths),
        reply,
    })? {
        find::Choice::Path(path) => Some(path),
        _ => None,
    }
}

pub fn fields(look: &Look, title: &'static str, fields: Vec<Field>) -> Option<Vec<String>> {
    if fields.is_empty() {
        return None;
    }
    match request(|reply| Request::Find {
        look: look.clone(),
        mode: find::Mode::Fields { title, fields },
        reply,
    })? {
        find::Choice::Fields(values) => Some(values),
        _ => None,
    }
}

fn sender() -> Option<&'static async_channel::Sender<Request>> {
    static INTERFACE: OnceLock<Option<async_channel::Sender<Request>>> = OnceLock::new();
    INTERFACE
        .get_or_init(|| {
            let (sender, receiver) = async_channel::unbounded();
            std::thread::Builder::new()
                .name("RustyFences interface".into())
                .spawn(move || {
                    gpui_platform::application()
                        .with_assets(rf_ui::IconAssets)
                        .with_quit_mode(QuitMode::Explicit)
                        .run(move |app| {
                            rf_ui::init(app, rf_ui::Interface::Workspace);
                            app.spawn(async move |cx| {
                                while let Ok(request) = receiver.recv().await {
                                    cx.update(|app| serve(app, request));
                                }
                            })
                            .detach();
                        });
                })
                .ok()?;
            Some(sender)
        })
        .as_ref()
}

fn request<T>(make: impl FnOnce(mpsc::Sender<T>) -> Request) -> Option<T> {
    request_modal(make, None)
}

fn request_modal<T>(
    make: impl FnOnce(mpsc::Sender<T>) -> Request,
    cancel_menu: Option<&AtomicBool>,
) -> Option<T> {
    let (reply, result) = mpsc::channel();
    sender()?.send_blocking(make(reply)).ok()?;
    loop {
        if super::window::UNINSTALL_REQUESTED.get() {
            if let Some(cancel) = cancel_menu {
                cancel.store(true, Ordering::Relaxed);
            }
            return None;
        }
        match result.recv_timeout(Duration::from_millis(8)) {
            Ok(value) => return Some(value),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        // SAFETY: This is a modal pump on the fence thread. Win32 uses the writable MSG, and
        // dispatch only queues fence actions for the existing outer event loop.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    if let Some(cancel) = cancel_menu {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    PostQuitMessage(msg.wParam.0 as i32);
                    return None;
                }
                if let Some(cancel) = cancel_menu {
                    // A click delivered to this thread is outside the GPUI menu. Escape can
                    // also land here when Windows keeps keyboard focus on the fence.
                    if matches!(
                        msg.message,
                        WM_LBUTTONDOWN
                            | WM_RBUTTONDOWN
                            | WM_MBUTTONDOWN
                            | WM_LBUTTONDBLCLK
                            | WM_RBUTTONDBLCLK
                            | WM_MBUTTONDBLCLK
                    ) {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    if msg.message == WM_KEYDOWN && msg.wParam.0 == usize::from(VK_ESCAPE.0) {
                        cancel.store(true, Ordering::Relaxed);
                        continue;
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

pub fn menu<T>(
    owner: HWND,
    rows: Vec<super::menu::Row<T>>,
    look: &Look,
    point: POINT,
    glass: bool,
) -> Option<T> {
    let mut actions = Vec::new();
    let rows = menu::Entry::collect(rows, &mut actions, look.locale());
    let cancel = Arc::new(AtomicBool::new(false));
    // SAFETY: The caller owns this window. These calls request focus and record the actual
    // foreground, which can remain on the invoking window during the popup's lifetime.
    let foreground = unsafe {
        let _ = SetForegroundWindow(owner);
        GetForegroundWindow()
    };
    let invocation = menu::Invocation::new(owner, foreground, cancel.clone());
    let selected = request_modal(
        |reply| Request::Menu {
            rows,
            look: look.clone(),
            point,
            glass,
            invocation,
            reply,
        },
        Some(&cancel),
    )?;
    actions.get_mut(selected)?.take()
}

pub fn settings(
    appearance: Appearance,
    host: &Look,
    available: bool,
    fences: Vec<FenceOptions>,
    current: Option<String>,
    reply: mpsc::Sender<SettingsEvent>,
) -> Result<(), String> {
    let request = Request::Settings {
        appearance,
        host: host.clone(),
        available,
        fences,
        current,
        reply,
    };
    sender()
        .and_then(|sender| sender.try_send(request).ok())
        .ok_or_else(|| "Could not open RustyFences Settings.".into())
}

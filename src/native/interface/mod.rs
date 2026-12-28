mod find;
mod menu;
mod settings;
mod surface;

#[cfg(test)]
pub(crate) use menu::test_cascade;

use super::system::Look;
use gpui::{App, QuitMode};
use rustyfences::layout::Appearance;
use std::sync::{OnceLock, mpsc};
use std::time::Duration;
use windows::Win32::Foundation::POINT;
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
        reply: mpsc::Sender<usize>,
    },
    Settings {
        appearance: Appearance,
        host: Look,
        available: bool,
        reply: mpsc::Sender<Appearance>,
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
            reply,
        } => menu::show(app, rows, look, point, glass, reply),
        Request::Settings {
            appearance,
            host,
            available,
            reply,
        } => settings::show(app, appearance, host, available, reply),
    }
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
    let (reply, result) = mpsc::channel();
    sender()?.send_blocking(make(reply)).ok()?;
    loop {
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
                    PostQuitMessage(msg.wParam.0 as i32);
                    return None;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

pub fn menu<T>(
    rows: Vec<super::menu::Row<T>>,
    look: &Look,
    point: POINT,
    glass: bool,
) -> Option<T> {
    let mut actions = Vec::new();
    let rows = menu::Entry::collect(rows, &mut actions);
    let selected = request(|reply| Request::Menu {
        rows,
        look: look.clone(),
        point,
        glass,
        reply,
    })?;
    actions.get_mut(selected)?.take()
}

pub fn settings(appearance: Appearance, host: &Look, available: bool) -> Option<Appearance> {
    request(|reply| Request::Settings {
        appearance,
        host: host.clone(),
        available,
        reply,
    })
}

use super::{
    App, Ole,
    desktop_files::DesktopFiles,
    frame_clock, interface, startup,
    system::{self, Look},
    updates,
    window::{self, Command},
};
use rustyfences::layout::Layout;
use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, ReleaseMutex, WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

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
    if startup::is_dispatch(args_os) {
        return startup::dispatch();
    }
    let (command, mut look) = args(args_os)?;
    let path = if matches!(command, Command::PrepareUninstall) {
        let directory = system::config_directory()?;
        match directory.canonicalize() {
            Ok(directory) => directory.join("layout.json"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return DesktopFiles::for_profile(&directory.join("layout.json")).restore();
            }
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
        prepare_uninstall(PCWSTR(class.as_ptr()))?;
        let startup = startup::unregister(&path);
        let visibility = DesktopFiles::for_profile(&path).restore();
        return startup.and(visibility);
    }
    if matches!(
        command,
        Command::ToggleHidden | Command::DesktopClick | Command::Hide | Command::Quit
    ) {
        // SAFETY: The profile-specific controller class is terminated and Win32 only looks it up.
        match unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) } {
            Ok(hwnd) => {
                if !window::send(hwnd, command) && !matches!(command, Command::DesktopClick) {
                    return Err("The running instance did not accept the request.".into());
                }
            }
            Err(_) if matches!(command, Command::Quit) => {
                return DesktopFiles::for_profile(&path).restore();
            }
            Err(_) => {}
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
    let first_launch = matches!(command, Command::Open)
        && !path.exists()
        && !args_os.iter().any(|arg| arg == "--background");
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
    let desktop_order_watch = super::desktop_order::Watch::start(control);
    app.desktop_files = DesktopFiles::for_profile(&app.path);
    app.desktop_watch = true;
    app.daily_backup = true;
    app.poll_desktops();
    app.frame_clock = frame_clock::Clock::spawn(control);
    window::tray(control, true);
    window::hotkeys(control, true);
    app.reconcile()?;
    if !first_launch || !interface::welcome(app.host_look.clone(), app.settings_tx.clone()) {
        app.command(command)?;
    }
    // SAFETY: The timer posts only to our live controller, with no registered callback.
    if unsafe { SetTimer(Some(control), 1, 24, None) } == 0 {
        return Err("The fence timer could not start.".into());
    }
    let updater = updates::start();
    let mut msg = MSG::default();
    loop {
        // SAFETY: msg is a writable MSG. This pump runs on the thread that owns the windows.
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) }.0;
        if status <= 0 {
            if status < 0 {
                return Err(windows::core::Error::from_thread().to_string());
            }
            let uninstalling = app.exit_pending;
            drop(desktop_order_watch);
            drop(app);
            if let Some(updater) = updater
                && !uninstalling
            {
                updater.finish();
            }
            return Ok(());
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

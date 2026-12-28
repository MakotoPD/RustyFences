//! Adapted from PecoFence (Apache-2.0), crates/platform/src/frameclock.rs.
//! Request one update at the compositor's next tick. An idle fence only uses
//! the existing low-frequency input timer.

use super::window::FRAME;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{FreeLibrary, HANDLE, HMODULE, HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{s, w};

type WaitForClock = unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32;

struct Compositor {
    module: HMODULE,
    wait: WaitForClock,
}

impl Compositor {
    fn new() -> Option<Self> {
        // SAFETY: Load from System32 and resolve a documented export. The module stays
        // loaded until after the final call through this function pointer.
        unsafe {
            let module =
                LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            if let Some(proc) = GetProcAddress(module, s!("DCompositionWaitForCompositorClock")) {
                let wait =
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, WaitForClock>(proc);
                Some(Self { module, wait })
            } else {
                let _ = FreeLibrary(module);
                None
            }
        }
    }

    fn tick(&self) {
        // SAFETY: The export accepts a null array for zero additional handles.
        unsafe {
            (self.wait)(0, std::ptr::null(), 18);
        }
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        // SAFETY: This worker owns one LoadLibrary reference and has no subsequent calls.
        unsafe {
            let _ = FreeLibrary(self.module);
        }
    }
}

#[derive(Default)]
struct State {
    requested: bool,
    quit: bool,
}

pub struct Clock {
    state: Arc<(Mutex<State>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl Clock {
    pub fn spawn(controller: HWND) -> Option<Self> {
        let state = Arc::new(<(Mutex<State>, Condvar)>::default());
        let copy = state.clone();
        let hwnd = controller.0 as isize;
        let worker = thread::Builder::new()
            .name("RustyFences animation clock".into())
            .spawn(move || {
                let compositor = Compositor::new();
                let (state, wake) = &*copy;
                loop {
                    let Ok(mut next) = wake
                        .wait_while(state.lock().expect("animation state"), |state| {
                            !state.requested && !state.quit
                        })
                    else {
                        break;
                    };
                    if next.quit {
                        break;
                    }
                    next.requested = false;
                    drop(next);
                    let start = Instant::now();
                    if let Some(compositor) = &compositor {
                        compositor.tick();
                    } else {
                        // SAFETY: DwmFlush synchronizes with the compositor on this worker.
                        unsafe {
                            let _ = windows::Win32::Graphics::Dwm::DwmFlush();
                        }
                    }
                    if start.elapsed() < Duration::from_millis(2) {
                        thread::sleep(Duration::from_millis(8));
                    }
                    // SAFETY: App drops this clock before destroying its controller. This message
                    // has no borrowed data and posts asynchronously to the controller's UI thread.
                    unsafe {
                        let _ =
                            PostMessageW(Some(HWND(hwnd as *mut _)), FRAME, WPARAM(0), LPARAM(0));
                    }
                }
            })
            .ok()?;
        Some(Self {
            state,
            worker: Some(worker),
        })
    }

    pub fn request(&self) {
        let (state, wake) = &*self.state;
        state.lock().expect("animation state").requested = true;
        wake.notify_one();
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        let (state, wake) = &*self.state;
        state.lock().expect("animation state").quit = true;
        wake.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

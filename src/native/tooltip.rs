use super::{system, view, window};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::{Controls::*, WindowsAndMessaging::*};
use windows::core::{PCWSTR, PWSTR};

const DELAY: Duration = Duration::from_millis(570);
const SHOW_FOR: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(super) struct Tooltip {
    native: Option<TipWindow>,
    candidate: Option<Candidate>,
}

struct Candidate {
    owner: HWND,
    file: PathBuf,
    anchor: POINT,
    since: Instant,
    shown: bool,
}

impl Tooltip {
    pub fn reset(&mut self) {
        self.candidate = None;
        if let Some(native) = &mut self.native {
            native.hide();
        }
    }

    pub fn tick(&mut self, control: HWND, under: HWND, point: POINT, now: Instant) {
        let Some(scene) = window::scene(under) else {
            self.reset();
            return;
        };
        let local = window::local(under, point);
        let view::Hit::Item(index) = scene.hit(view::client(under), local.x, local.y) else {
            self.reset();
            return;
        };
        let path = &scene.paths[index];
        let tolerance = system::px(4, scene.dpi);
        let same_target = self.candidate.as_ref().is_some_and(|candidate| {
            candidate.owner == under
                && candidate.file == *path
                && candidate.anchor.x.abs_diff(point.x) <= tolerance
                && candidate.anchor.y.abs_diff(point.y) <= tolerance
        });
        if !same_target {
            self.reset();
            self.candidate = Some(Candidate {
                owner: under,
                file: path.clone(),
                anchor: point,
                since: now,
                shown: false,
            });
            return;
        }
        let candidate = self.candidate.as_mut().expect("tooltip candidate");
        let elapsed = now.saturating_duration_since(candidate.since);
        if elapsed >= DELAY + SHOW_FOR {
            if let Some(native) = &mut self.native {
                native.hide();
            }
        } else if elapsed >= DELAY && !candidate.shown {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            let mut text = name.into_owned();
            if let Some(detail) = scene.details.get(index).filter(|detail| !detail.is_empty()) {
                text.push('\n');
                text.push_str(detail);
            }
            if let Some(parent) = path.parent() {
                text.push('\n');
                text.push_str(&parent.to_string_lossy());
            }
            if self.native.is_none() {
                self.native = TipWindow::new(control).ok();
            }
            if let Some(native) = &mut self.native {
                native.show(&text, point, scene.dpi);
            }
            candidate.shown = true;
        }
    }
}

struct TipWindow {
    hwnd: HWND,
    owner: HWND,
    text: Vec<u16>,
    visible: bool,
}

impl TipWindow {
    fn new(owner: HWND) -> windows::core::Result<Self> {
        let common = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        // SAFETY: The caller owns the live controller. Common controls reads this static-sized
        // initialization, and the tooltip uses the registered system window class.
        let hwnd = unsafe {
            InitCommonControlsEx(&common).ok()?;
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT,
                TOOLTIPS_CLASSW,
                PCWSTR::null(),
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                0,
                0,
                0,
                0,
                Some(owner),
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        };
        let mut tip = Self {
            hwnd,
            owner,
            text: vec![0],
            visible: false,
        };
        let tool = tip.tool();
        // SAFETY: The control registers the supplied tool synchronously. Its text buffer stays
        // live on TipWindow and future text updates replace it via TTM_UPDATETIPTEXTW.
        let added = unsafe { SendMessageW(hwnd, TTM_ADDTOOLW, None, Some(tool_param(&tool))) };
        if added.0 == 0 {
            return Err(windows::core::Error::from_hresult(E_FAIL));
        }
        Ok(tip)
    }

    fn tool(&mut self) -> TTTOOLINFOW {
        TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_TRACK | TTF_ABSOLUTE | TTF_TRANSPARENT,
            hwnd: self.owner,
            uId: 1,
            lpszText: PWSTR(self.text.as_mut_ptr()),
            ..Default::default()
        }
    }

    fn show(&mut self, text: &str, point: POINT, dpi: u32) {
        self.hide();
        self.text = system::wide(text);
        let tool = self.tool();
        let limit = system::px(360, dpi);
        let mut rect = RECT::default();
        // SAFETY: These synchronous control messages read the live tool struct and text.
        // The tooltip is measured before we position it inside the current monitor work area.
        unsafe {
            SendMessageW(
                self.hwnd,
                TTM_SETMAXTIPWIDTH,
                None,
                Some(LPARAM(limit as isize)),
            );
            SendMessageW(self.hwnd, TTM_UPDATETIPTEXTW, None, Some(tool_param(&tool)));
            SendMessageW(self.hwnd, TTM_TRACKPOSITION, None, Some(LPARAM(0)));
            SendMessageW(
                self.hwnd,
                TTM_TRACKACTIVATE,
                Some(WPARAM(1)),
                Some(tool_param(&tool)),
            );
            let _ = GetWindowRect(self.hwnd, &mut rect);
        }
        let area = system::work_at(point);
        let size = system::bounds(rect);
        let x = point.x.saturating_add_unsigned(system::px(12, dpi));
        let below = point.y.saturating_add_unsigned(system::px(22, dpi));
        let y = if below.saturating_add_unsigned(size.height) <= area.bottom() {
            below
        } else {
            point
                .y
                .saturating_sub_unsigned(size.height.saturating_add(system::px(5, dpi)))
        };
        let target = rustyfences::layout::Bounds { x, y, ..size }.fitted(area);
        system::place(self.hwnd, target);
        self.visible = true;
    }

    fn hide(&mut self) {
        if std::mem::take(&mut self.visible) {
            let tool = self.tool();
            // SAFETY: The tooltip and its tool are live. Deactivation does not delete the tool.
            unsafe {
                SendMessageW(
                    self.hwnd,
                    TTM_TRACKACTIVATE,
                    Some(WPARAM(0)),
                    Some(tool_param(&tool)),
                );
            }
        }
    }
}

impl Drop for TipWindow {
    fn drop(&mut self) {
        window::destroy(self.hwnd, false);
    }
}

fn tool_param(tool: &TTTOOLINFOW) -> LPARAM {
    LPARAM((tool as *const TTTOOLINFOW) as isize)
}

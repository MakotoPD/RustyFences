use rustyfences::layout::{Bounds, Layout, Material};
use serde::Deserialize;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Controls::{Dialogs::*, MARGINS};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
    ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

pub fn rect(b: Bounds) -> RECT {
    RECT {
        left: b.x,
        top: b.y,
        right: b.right(),
        bottom: b.bottom(),
    }
}

pub fn bounds(r: RECT) -> Bounds {
    Bounds {
        x: r.left,
        y: r.top,
        width: r.right.abs_diff(r.left),
        height: r.bottom.abs_diff(r.top),
    }
}

pub fn cursor() -> POINT {
    let mut point = POINT::default();
    // SAFETY: Win32 writes to the initialized, writable POINT.
    unsafe {
        let _ = GetCursorPos(&mut point);
    }
    point
}

pub fn work_at(point: POINT) -> Bounds {
    // SAFETY: The monitor handle is used only to fill a local MONITORINFO with the declared size.
    unsafe { work_area(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)) }
}

pub fn work_for(b: Bounds) -> Bounds {
    // SAFETY: The RECT is valid for this call and MonitorFromRect returns a display handle.
    unsafe { work_area(MonitorFromRect(&rect(b), MONITOR_DEFAULTTONEAREST)) }
}

fn work_area(monitor: HMONITOR) -> Bounds {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info has the size declared in cbSize. Virtual screen metrics require no pointers.
    unsafe {
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            bounds(info.rcWork)
        } else {
            virtual_screen()
        }
    }
}

pub fn virtual_screen() -> Bounds {
    // SAFETY: These metric identifiers require no additional input.
    unsafe {
        Bounds {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            width: GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as u32,
            height: GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as u32,
        }
    }
}

pub fn dpi(hwnd: HWND) -> u32 {
    // SAFETY: hwnd is a window of this thread. A zero result is handled by the fallback.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 96 } else { dpi }
}

pub fn px(value: u32, dpi: u32) -> u32 {
    (value * dpi + 48) / 96
}

pub fn color(rgb: [u8; 3]) -> COLORREF {
    COLORREF(u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]))
}

pub fn pick_color(hwnd: HWND, initial: [u8; 3]) -> Option<[u8; 3]> {
    let mut custom = [COLORREF(0); 16];
    let mut options = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: color(initial),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    // SAFETY: CHOOSECOLORW and its 16-entry buffer stay writable for the modal call.
    unsafe { ChooseColorW(&mut options) }.as_bool().then(|| {
        let [red, green, blue, _] = options.rgbResult.0.to_le_bytes();
        [red, green, blue]
    })
}

pub fn pick_folder(hwnd: HWND) -> Option<PathBuf> {
    // SAFETY: The UI thread is initialized by OleInitialize and owns hwnd. The string returned by
    // IShellItem is allocated by COM and released after copying it.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog
            .SetOptions(dialog.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        dialog.Show(Some(hwnd)).ok()?;
        let path = dialog
            .GetResult()
            .ok()?
            .GetDisplayName(SIGDN_FILESYSPATH)
            .ok()?;
        let owned = OsString::from_wide(path.as_wide());
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0.cast()));
        Some(PathBuf::from(owned))
    }
}

pub fn open_path(hwnd: HWND, path: &Path) -> bool {
    if path.is_dir() {
        let executable = std::env::var_os("RUSTYFILES_EXE")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .map(|p| p.join("rustyfiles/current/rustyfiles.exe"))
            });
        if executable
            .filter(|exe| exe.is_file())
            .is_some_and(|exe| std::process::Command::new(exe).arg(path).spawn().is_ok())
        {
            return true;
        }
    }
    let path = wide(path);
    // SAFETY: The verb and path are null-terminated and live through the synchronous call.
    unsafe {
        ShellExecuteW(
            Some(hwnd),
            w!("open"),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    }
}

pub fn load(path: &Path) -> Result<Layout, String> {
    let layout: Layout = match File::open(path) {
        Ok(file) => {
            serde_json::from_reader(BufReader::new(file)).map_err(|error| error.to_string())?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Layout::default(),
        Err(error) => return Err(error.to_string()),
    };
    layout.validate()?;
    Ok(layout)
}

pub fn save(path: &Path, layout: &Layout) -> Result<(), String> {
    fn write(path: &Path, layout: &Layout) -> Result<(), Box<dyn std::error::Error>> {
        fs::create_dir_all(path.parent().ok_or("missing configuration directory")?)?;
        let temporary = path.with_extension("json.tmp");
        let mut writer = BufWriter::new(File::create(&temporary)?);
        serde_json::to_writer_pretty(&mut writer, layout)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        drop(writer);
        let from = wide(&temporary);
        let to = wide(path);
        // SAFETY: Both strings are null-terminated and live for the call. The single instance
        // owns the temporary file, alongside the destination on the same filesystem.
        unsafe {
            MoveFileExW(
                PCWSTR(from.as_ptr()),
                PCWSTR(to.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )?;
        }
        Ok(())
    }
    write(path, layout).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn config_path() -> Result<PathBuf, String> {
    let dir = std::env::var_os("RUSTYFENCES_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("RUSTYFILES_CONFIG_DIR")
                .map(|dir| PathBuf::from(dir).join("rustyfences"))
        })
        .or_else(|| std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("rustyfences")))
        .ok_or("No settings directory is available.")?;
    // Resolve aliases before using the path as part of the instance name.
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let dir = dir
        .canonicalize()
        .map_err(|error| format!("{}: {error}", dir.display()))?;
    Ok(dir.join("layout.json"))
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Palette {
    window: String,
    text: String,
    text_secondary: String,
    accent: String,
    border: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: String,
    material: String,
    pub font: String,
    pub text_percent: u32,
    accent: String,
    colors: Palette,
    glass: Option<GlassPreferences>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
struct GlassPreferences {
    frost: f32,
    tint: f32,
    refraction: f32,
    saturation: f32,
    surface: u8,
}

impl Default for GlassPreferences {
    fn default() -> Self {
        let defaults = rf_glass::LookParams::DEFAULT;
        Self {
            frost: defaults.frost,
            tint: defaults.tint,
            refraction: defaults.refraction,
            saturation: defaults.saturation,
            surface: 50,
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            material: "solid".into(),
            font: "Segoe UI".into(),
            text_percent: 100,
            accent: String::new(),
            colors: Palette::default(),
            glass: None,
        }
    }
}

fn hex_rgb(text: &str) -> Option<[u8; 3]> {
    let text = text.strip_prefix('#')?;
    if !text.is_ascii() || !matches!(text.len(), 6 | 8) {
        return None;
    }
    Some([
        u8::from_str_radix(&text[..2], 16).ok()?,
        u8::from_str_radix(&text[2..4], 16).ok()?,
        u8::from_str_radix(&text[4..6], 16).ok()?,
    ])
}

impl Look {
    pub fn dark(&self) -> bool {
        self.theme != "light"
    }
    pub fn surface(&self) -> [u8; 3] {
        hex_rgb(&self.colors.window).unwrap_or(if self.dark() {
            [27, 33, 45]
        } else {
            [244, 246, 250]
        })
    }
    pub fn text(&self) -> [u8; 3] {
        hex_rgb(&self.colors.text).unwrap_or(if self.dark() {
            [242, 246, 253]
        } else {
            [25, 32, 45]
        })
    }
    pub fn muted(&self) -> [u8; 3] {
        hex_rgb(&self.colors.text_secondary).unwrap_or(if self.dark() {
            [171, 183, 204]
        } else {
            [72, 84, 105]
        })
    }
    pub fn accent(&self) -> [u8; 3] {
        hex_rgb(&self.accent)
            .or_else(|| hex_rgb(&self.colors.accent))
            .unwrap_or([109, 167, 255])
    }
    pub fn border(&self) -> [u8; 3] {
        hex_rgb(&self.colors.border).unwrap_or(self.muted())
    }
    pub fn material(&self, choice: Material) -> Material {
        match choice {
            Material::Host => match self.material.as_str() {
                "mica" => Material::Glass,
                "mica_alt" => Material::MicaAlt,
                "acrylic" => Material::Blur,
                "glass" => Material::LiquidGlass,
                _ => Material::Solid,
            },
            choice => choice,
        }
    }

    pub fn apply_glass(&self) {
        let preferences = self.glass.clone().unwrap_or_default();
        rf_glass::set_look(rf_glass::LookParams {
            frost: preferences.frost,
            tint: preferences.tint,
            refraction: preferences.refraction,
            saturation: preferences.saturation,
        });
    }

    pub fn glass_alpha(&self) -> u8 {
        let surface = self.glass.as_ref().map_or(50, |look| look.surface.min(100));
        1 + (u16::from(surface) * 144 / 100) as u8
    }
}

pub struct LookFile {
    path: Option<PathBuf>,
    stamp: Option<SystemTime>,
}

impl LookFile {
    pub fn new() -> Self {
        let path = std::env::var_os("RUSTYFILES_LOOK")
            .map(PathBuf::from)
            .or_else(|| {
                let path = std::env::current_exe().ok()?;
                Some(path.parent()?.parent()?.parent()?.join("look.json"))
            });
        Self { path, stamp: None }
    }

    pub fn refresh(&mut self) -> Option<Look> {
        let path = self.path.as_ref()?;
        let stamp = fs::metadata(path).ok()?.modified().ok()?;
        if self.stamp == Some(stamp) {
            return None;
        }
        let look = serde_json::from_reader(BufReader::new(File::open(path).ok()?)).ok()?;
        self.stamp = Some(stamp);
        Some(look)
    }
}

pub fn backdrop(hwnd: HWND, style: Material, dark: bool) -> bool {
    let backdrop = match style {
        Material::Glass => DWMSBT_MAINWINDOW,
        Material::MicaAlt => DWMSBT_TABBEDWINDOW,
        Material::Blur => DWMSBT_TRANSIENTWINDOW,
        _ => DWMSBT_NONE,
    };
    let attr = |key, value: i32| {
        // SAFETY: Each attribute below takes a pointer to a 4-byte value valid for this call.
        unsafe { DwmSetWindowAttribute(hwnd, key, (&raw const value).cast(), 4) }.is_ok()
    };
    attr(DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
    attr(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
    let accepted = attr(DWMWA_SYSTEMBACKDROP_TYPE, backdrop.0);
    let extends = accepted && backdrop != DWMSBT_NONE;
    let margin = if extends { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: margin,
        cxRightWidth: margin,
        cyTopHeight: margin,
        cyBottomHeight: margin,
    };
    // SAFETY: hwnd is a fence window and the C-layout margins stay alive throughout the call.
    let extended = unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }.is_ok();
    extends && extended
}

pub fn place(hwnd: HWND, b: Bounds) {
    // SAFETY: Only our window's geometry is changed. The dimensions are fitted to a real monitor.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            b.x,
            b.y,
            b.width as i32,
            b.height as i32,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

pub fn scratch_preview_property() -> Option<Vec<u16>> {
    let profile = std::env::var_os("RUSTYFILES_CONFIG_DIR")?;
    // Same property name as the RustyFiles patch, scoped to the inherited profile path.
    let key = profile
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    Some(wide(format!("rustyfiles.ScratchDesktopPreview.{key:016x}")))
}

pub fn sync_desktop(fences: &[HWND], scratch_preview: Option<&[u16]>) {
    if fences.is_empty() {
        return;
    }
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> windows::core::BOOL {
        // SAFETY: EnumWindows runs synchronously on the calling thread with a pointer to its Vec.
        unsafe {
            let windows = &mut *(data.0 as *mut Vec<HWND>);
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            if IsWindowVisible(hwnd).as_bool() && cloaked == 0 {
                windows.push(hwnd);
            }
        }
        true.into()
    }

    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: EnumWindows retains no pointer. The other APIs inspect the enumerated handles
    // and only change the z-order of our own fences. The optional profile property is null-terminated.
    unsafe {
        for &hwnd in fences {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        let _ = EnumWindows(Some(collect), LPARAM((&raw mut windows) as isize));
        let shell = GetShellWindow();
        let desktop = windows.iter().position(|&hwnd| {
            hwnd == shell
                || !GetPropW(hwnd, w!("rustyfiles.DesktopCover")).is_invalid()
                || scratch_preview
                    .is_some_and(|property| !GetPropW(hwnd, PCWSTR(property.as_ptr())).is_invalid())
                || FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok()
        });
        let Some(desktop) = desktop else { return };
        let set = |hwnd, after| {
            let _ = SetWindowPos(
                hwnd,
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        };
        let mut after = None;
        for &hwnd in windows[..desktop].iter().rev() {
            if !fences.contains(&hwnd) {
                after = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0)
                    .then_some(hwnd);
                break;
            }
        }
        let first = after
            .and_then(|h| {
                windows
                    .iter()
                    .position(|&candidate| candidate == h)
                    .map(|index| index + 1)
            })
            .unwrap_or_else(|| {
                windows
                    .iter()
                    .position(|&h| GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0)
                    .unwrap_or(desktop)
            });
        if first <= desktop && &windows[first..desktop] == fences {
            return;
        }
        for &hwnd in fences {
            if let Some(after) = after {
                set(hwnd, after);
            } else {
                set(hwnd, HWND_TOPMOST);
                set(hwnd, HWND_NOTOPMOST);
            }
            after = Some(hwnd);
        }
    }
}

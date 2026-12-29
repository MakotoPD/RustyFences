use rustyfences::layout::{Appearance, Bounds, GlassAppearance, Layout, Material, Theme};
use serde::Deserialize;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::Storage::FileSystem::{
    MOVE_FILE_FLAGS, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Controls::{Dialogs::*, MARGINS};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, FileOpenDialog,
    FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellLinkW,
    SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, SIGDN_FILESYSPATH, SLGP_RAWPATH, ShellExecuteExW,
    ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Interface, PCWSTR, w};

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

pub fn work_areas() -> Vec<Bounds> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: EnumDisplayMonitors invokes this callback synchronously with a live Vec.
        let areas = unsafe { &mut *(data.0 as *mut Vec<Bounds>) };
        areas.push(work_area(monitor));
        TRUE
    }
    let mut areas: Vec<Bounds> = Vec::new();
    // SAFETY: The callback uses the stack allocation only during synchronous enumeration.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM((&mut areas as *mut Vec<Bounds>) as isize),
        );
    }
    areas.sort_by_key(|area| (area.x, area.y, area.width, area.height));
    areas.dedup();
    areas
}

pub fn rename_path(from: &Path, to: &Path) -> Result<(), String> {
    let source = wide(from.as_os_str());
    let destination = wide(to.as_os_str());
    // SAFETY: Both strings are live and NUL-terminated. This move cannot replace a target.
    unsafe {
        MoveFileExW(
            PCWSTR(source.as_ptr()),
            PCWSTR(destination.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
    }
    .map_err(|error| {
        format!(
            "Could not rename {} to {}. {error}",
            from.display(),
            to.display()
        )
    })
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

pub fn dpi_at(point: POINT) -> u32 {
    let (mut x, mut y) = (96, 96);
    // SAFETY: The monitor comes from a valid screen point and the DPI outputs are writable.
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    x.max(96)
}

pub fn clock_text() -> (String, String) {
    // SAFETY: Reads the local clock into a value owned by this thread.
    let time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (
        format!("{:02}:{:02}", time.wHour, time.wMinute),
        format!("{:04}-{:02}-{:02}", time.wYear, time.wMonth, time.wDay),
    )
}

pub fn local_file_date(time: SystemTime) -> Option<rustyfences::date_group::CivilDate> {
    let seconds = if let Ok(duration) = time.duration_since(SystemTime::UNIX_EPOCH) {
        i64::try_from(duration.as_secs()).ok()?
    } else {
        let duration = SystemTime::UNIX_EPOCH.duration_since(time).ok()?;
        -i64::try_from(duration.as_secs()).ok()? - i64::from(duration.subsec_nanos() > 0)
    };
    let ticks = u64::try_from(seconds.checked_add(11_644_473_600)?)
        .ok()?
        .checked_mul(10_000_000)?;
    let file_time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut universal, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: Both initialized writable buffers live through Win32's UTC and time-zone conversions.
    unsafe {
        use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
        FileTimeToSystemTime(&file_time, &mut universal).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &universal, &mut local).ok()?;
    }
    Some(rustyfences::date_group::CivilDate {
        year: local.wYear,
        month: local.wMonth,
        day: local.wDay,
    })
}

#[derive(Clone)]
pub(super) struct FileDetails {
    pub date: String,
    pub kind: String,
    pub size: String,
}

impl FileDetails {
    pub fn summary(&self) -> String {
        [&self.kind, &self.size, &self.date]
            .into_iter()
            .filter(|value| !value.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("  ")
    }
}

pub(super) fn describe_file(
    path: &Path,
    entry: Option<&rustyfences::organize::Entry>,
) -> FileDetails {
    let kind = if entry.is_some_and(|entry| entry.folder) {
        "Folder".into()
    } else {
        path.extension()
            .map_or_else(|| "File".into(), |ext| ext.to_string_lossy().to_uppercase())
    };
    let size = entry
        .filter(|entry| !entry.folder)
        .map_or_else(String::new, |entry| {
            if entry.bytes >= 1048576 {
                format!("{:.1} MB", entry.bytes as f64 / 1048576.)
            } else if entry.bytes >= 1024 {
                format!("{:.1} KB", entry.bytes as f64 / 1024.)
            } else {
                format!("{} B", entry.bytes)
            }
        });
    let date = entry
        .and_then(|entry| entry.newest)
        .and_then(local_file_date)
        .map_or_else(String::new, |date| {
            format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
        });
    FileDetails { date, kind, size }
}

pub fn px(value: u32, dpi: u32) -> u32 {
    (value * dpi + 48) / 96
}

pub fn color(rgb: [u8; 3]) -> COLORREF {
    COLORREF(u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]))
}

pub const COLOR_PRESETS: [([u8; 3], &str); 8] = [
    ([105, 118, 135], "Slate"),
    ([198, 76, 80], "Red"),
    ([223, 123, 51], "Orange"),
    ([207, 165, 53], "Yellow"),
    ([69, 150, 88], "Green"),
    ([47, 151, 148], "Teal"),
    ([55, 116, 210], "Blue"),
    ([142, 100, 203], "Purple"),
];

pub fn pick_color(hwnd: HWND, initial: [u8; 3]) -> Option<[u8; 3]> {
    let mut custom = [color(initial); 16];
    for (entry, (rgb, _)) in custom.iter_mut().zip(COLOR_PRESETS) {
        *entry = color(rgb);
    }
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

pub fn pick_font(hwnd: HWND, initial: &str) -> Option<String> {
    let mut font = LOGFONTW::default();
    for (out, unit) in font
        .lfFaceName
        .iter_mut()
        .take(31)
        .zip(initial.encode_utf16())
    {
        *out = unit;
    }
    font.lfHeight = -(px(14, dpi(hwnd)) as i32);
    let mut options = CHOOSEFONTW {
        lStructSize: size_of::<CHOOSEFONTW>() as u32,
        hwndOwner: hwnd,
        lpLogFont: &mut font,
        Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_NOSCRIPTSEL,
        ..Default::default()
    };
    // SAFETY: The CHOOSEFONTW and its LOGFONT stay writable through the modal call.
    unsafe { ChooseFontW(&mut options) }.as_bool().then(|| {
        let length = font
            .lfFaceName
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(font.lfFaceName.len());
        String::from_utf16_lossy(&font.lfFaceName[..length])
    })
}

pub fn pick_folder(hwnd: HWND) -> Option<PathBuf> {
    pick_item(hwnd, true, None)
}

pub fn desktop_folder() -> Result<PathBuf, String> {
    if let Some(scratch) = std::env::var_os("RUSTYFILES_DESKTOP_DIR") {
        let scratch = PathBuf::from(scratch);
        if scratch.is_absolute() && scratch.is_dir() {
            return Ok(scratch);
        }
        return Err("The RustyFiles scratch desktop directory is unavailable.".into());
    }
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Desktop)
}

pub fn desktop_roots() -> Result<Vec<PathBuf>, String> {
    let mut roots = vec![desktop_folder()?];
    let public = if std::env::var_os("RUSTYFILES_DESKTOP_DIR").is_some() {
        std::env::var_os("RUSTYFENCES_PUBLIC_DESKTOP_DIR").map(PathBuf::from)
    } else {
        known_folder(&windows::Win32::UI::Shell::FOLDERID_PublicDesktop).ok()
    };
    if let Some(public) = public.filter(|path| path.is_absolute() && path.is_dir())
        && super::paths::comparison(&public) != super::paths::comparison(&roots[0])
    {
        roots.push(public);
    }
    Ok(roots)
}

pub(super) fn known_folder(id: &windows::core::GUID) -> Result<PathBuf, String> {
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: The UI thread initialized COM. SHGetKnownFolderPath allocates the returned
    // terminated string, which is copied into an owned path before freeing it.
    unsafe {
        let value =
            SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|error| error.to_string())?;
        let result = PathBuf::from(OsString::from_wide(value.as_wide()));
        CoTaskMemFree(Some(value.0.cast()));
        Ok(result)
    }
}

pub fn pick_icon(hwnd: HWND) -> Option<PathBuf> {
    pick_item(hwnd, false, None)
}

pub fn pick_import(hwnd: HWND) -> Option<PathBuf> {
    pick_item(hwnd, false, Some(w!("Import RustyFences configuration")))
}

pub fn pick_export(hwnd: HWND) -> Option<PathBuf> {
    // SAFETY: The UI thread owns hwnd and initialized COM. IFileSaveDialog handles the path
    // selection and confirms an overwrite before returning an existing destination.
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetDefaultExtension(w!("json")).ok()?;
        dialog.SetFileName(w!("rustyfences-layout.json")).ok()?;
        dialog
            .SetOptions(dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)
            .ok()?;
        dialog.Show(Some(hwnd)).ok()?;
        dialog_path(&dialog)
    }
}

fn dialog_path(dialog: &IFileDialog) -> Option<PathBuf> {
    // SAFETY: Windows's terminated path is copied while it is live, then freed once.
    unsafe {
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

fn pick_item(hwnd: HWND, folder: bool, title: Option<PCWSTR>) -> Option<PathBuf> {
    // SAFETY: The UI thread is initialized by OleInitialize and owns hwnd. The string returned by
    // IShellItem is allocated by COM and released after copying it.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Some(title) = title {
            dialog.SetTitle(title).ok()?;
        }
        dialog
            .SetOptions(
                dialog.GetOptions().ok()?
                    | FOS_FORCEFILESYSTEM
                    | if folder {
                        FOS_PICKFOLDERS
                    } else {
                        FOS_FILEMUSTEXIST
                    },
            )
            .ok()?;
        dialog.Show(Some(hwnd)).ok()?;
        dialog_path(&dialog)
    }
}

pub fn file_properties(hwnd: HWND, path: &Path) -> Result<(), String> {
    let path = wide(path);
    let mut args = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        hwnd,
        lpVerb: w!("properties"),
        lpFile: PCWSTR(path.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: The caller owns the window, the UI thread initialized OLE, and the structure
    // and both terminated strings remain live through ShellExecuteExW.
    unsafe { ShellExecuteExW(&mut args) }.map_err(|error| error.to_string())
}

pub fn shortcut_target(path: &Path) -> Option<String> {
    read_shortcut(path, false)
}

pub fn desktop_shortcut_target(path: &Path) -> Option<String> {
    read_shortcut(path, true)
}

fn read_shortcut(path: &Path, with_arguments: bool) -> Option<String> {
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("url") {
        let mut bytes = Vec::new();
        File::open(path)
            .ok()?
            .take(65_536)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.starts_with(&[255, 254]) {
            let chars: Vec<_> = bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .collect();
            return url_target(&String::from_utf16_lossy(&chars));
        }
        return url_target(&String::from_utf8_lossy(&bytes));
    }
    if !extension.eq_ignore_ascii_case("lnk") {
        return None;
    }
    let path = wide(path);
    let mut buffer = vec![0u16; 32_768];
    let decode = |buffer: &[u16]| {
        let end = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    };
    // SAFETY: The scanner initialized COM. The buffers are writable and the shell link
    // reads only the stored path and arguments, without resolving or launching its target.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>()
            .ok()?
            .Load(PCWSTR(path.as_ptr()), STGM_READ)
            .ok()?;
        let mut target = link
            .GetPath(&mut buffer, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()
            .map_or_else(String::new, |()| decode(&buffer));
        if with_arguments {
            buffer.fill(0);
            if link.GetArguments(&mut buffer).is_ok() && buffer[0] != 0 {
                if !target.is_empty() {
                    target.push(' ');
                }
                target.push_str(&decode(&buffer));
            }
        }
        (!target.is_empty()).then_some(target)
    }
}

fn url_target(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        (key.eq_ignore_ascii_case("url") && !value.is_empty()).then(|| value.trim().to_owned())
    })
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
    match File::open(path) {
        Ok(file) => read_layout(file),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Layout::default()),
        Err(error) => Err(error.to_string()),
    }
}

pub fn read_copy(path: &Path) -> Result<Layout, String> {
    let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    read_layout(file)
}

fn read_layout(file: File) -> Result<Layout, String> {
    let mut layout: Layout =
        serde_json::from_reader(BufReader::new(file)).map_err(|error| error.to_string())?;
    layout.validate()?;
    super::paths::normalize_layout(&mut layout);
    Ok(layout)
}

pub fn save(path: &Path, layout: &Layout) -> Result<(), String> {
    save_json(path, layout)
}

pub fn save_json(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    fn write(path: &Path, value: &impl serde::Serialize) -> Result<(), Box<dyn std::error::Error>> {
        fs::create_dir_all(path.parent().ok_or("missing configuration directory")?)?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let temporary = path.with_extension(format!("{}.{}.tmp", std::process::id(), sequence));
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let mut writer = BufWriter::new(file);
            serde_json::to_writer_pretty(&mut writer, value)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            writer.get_ref().sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result?;
        let from = wide(&temporary);
        let to = wide(path);
        // SAFETY: Both strings are null-terminated and live for the call. The single instance
        // owns the temporary file, alongside the destination on the same filesystem.
        let committed = unsafe {
            MoveFileExW(
                PCWSTR(from.as_ptr()),
                PCWSTR(to.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if committed.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        committed?;
        Ok(())
    }
    write(path, value).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn config_path() -> Result<PathBuf, String> {
    let dir = config_directory()?;
    // Resolve aliases before using the path as part of the instance name.
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let dir = dir
        .canonicalize()
        .map_err(|error| format!("{}: {error}", dir.display()))?;
    Ok(dir.join("layout.json"))
}

pub fn config_directory() -> Result<PathBuf, String> {
    std::env::var_os("RUSTYFENCES_CONFIG_DIR")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("RUSTYFILES_CONFIG_DIR")
                .filter(|path| !path.is_empty())
                .map(|dir| PathBuf::from(dir).join("rustyfences"))
        })
        .or_else(|| std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("rustyfences")))
        .ok_or_else(|| "No settings directory is available.".into())
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Palette {
    pub window: String,
    pub card: String,
    pub text: String,
    pub text_secondary: String,
    pub accent: String,
    pub accent_text: String,
    pub border: String,
    pub divider: String,
    pub hover: String,
    pub pressed: String,
    pub danger: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: String,
    pub language: String,
    material: String,
    pub menu_material: String,
    pub font: String,
    pub text_percent: u16,
    pub compact_menus: bool,
    pub compact_items: bool,
    animations: Option<bool>,
    accent: String,
    pub colors: Palette,
    glass: Option<GlassAppearance>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            language: String::new(),
            material: "solid".into(),
            menu_material: "automatic".into(),
            font: "Segoe UI".into(),
            text_percent: 100,
            compact_menus: false,
            compact_items: false,
            animations: None,
            accent: String::new(),
            colors: Palette::default(),
            glass: None,
        }
    }
}

pub fn hex_rgba(text: &str) -> Option<[u8; 4]> {
    let text = text.strip_prefix('#')?;
    if !text.is_ascii() || !matches!(text.len(), 6 | 8) {
        return None;
    }
    Some([
        u8::from_str_radix(&text[..2], 16).ok()?,
        u8::from_str_radix(&text[2..4], 16).ok()?,
        u8::from_str_radix(&text[4..6], 16).ok()?,
        if text.len() == 8 {
            u8::from_str_radix(&text[6..8], 16).ok()?
        } else {
            255
        },
    ])
}

fn hex_rgb(text: &str) -> Option<[u8; 3]> {
    let [red, green, blue, _] = hex_rgba(text)?;
    Some([red, green, blue])
}

pub fn blend(base: [u8; 3], tint: [u8; 3], alpha: u8) -> [u8; 3] {
    let alpha = u16::from(alpha);
    std::array::from_fn(|i| {
        ((u16::from(base[i]) * (255 - alpha) + u16::from(tint[i]) * alpha + 127) / 255) as u8
    })
}

pub struct ChromeColors {
    pub window: [u8; 3],
    pub card: [u8; 3],
    pub text: [u8; 3],
    pub muted: [u8; 3],
    pub accent: [u8; 3],
    pub accent_text: [u8; 3],
    pub danger: [u8; 3],
}

impl Look {
    pub(super) fn locale(&self) -> super::locale::Locale {
        super::locale::Locale::select(&self.language)
    }

    pub fn resolved(&self, appearance: &Appearance) -> Self {
        let mut look = self.clone();
        if let Some(language) = &appearance.language {
            look.language.clone_from(language);
        }
        if appearance.theme != Theme::Host {
            look.theme = match appearance.theme {
                Theme::Light => "light",
                Theme::Black => "black",
                _ => "dark",
            }
            .into();
            look.colors = Palette::default();
        }
        if let Some([r, g, b]) = appearance.accent {
            look.accent = format!("#{r:02X}{g:02X}{b:02X}");
            look.colors.accent_text.clear();
        } else if look.accent.is_empty() {
            look.accent.clone_from(&self.colors.accent);
        }
        if let Some(font) = appearance
            .font
            .as_ref()
            .filter(|font| !font.trim().is_empty())
        {
            look.font.clone_from(font);
        } else if look.font.trim().is_empty() {
            look.font = "Segoe UI".into();
        }
        look.text_percent = appearance
            .text_percent
            .unwrap_or(self.text_percent)
            .clamp(80, 175);
        look.compact_menus = appearance.compact_menus.unwrap_or(self.compact_menus);
        look.compact_items = appearance.compact_items.unwrap_or(self.compact_items);
        look.animations = appearance.animations.or(self.animations);
        look.glass = appearance.glass.or(self.glass);
        look
    }

    pub fn text_px(&self, size: u32, dpi: u32) -> u32 {
        px(size * u32::from(self.text_percent) / 100, dpi)
    }

    pub fn animations(&self) -> bool {
        self.animations.unwrap_or_else(|| {
            let mut active = BOOL(1);
            // SAFETY: SPI_GETCLIENTAREAANIMATION only reads the Windows preference into the BOOL.
            unsafe {
                let _ = SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some((&raw mut active).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                );
            }
            active.as_bool()
        })
    }

    pub fn chrome(&self) -> ChromeColors {
        let dark = self.dark();
        let base = match self.theme.as_str() {
            "black" => [0, 0, 0],
            "light" => [250; 3],
            _ => [32; 3],
        };
        let tint = |key: &str, background, default| {
            let [r, g, b, a] = hex_rgba(key).unwrap_or(default);
            blend(background, [r, g, b], a)
        };
        let window = tint(&self.colors.window, base, [base[0], base[1], base[2], 255]);
        let default_card = if dark { [43; 3] } else { [252; 3] };
        let [r, g, b] = default_card;
        let card = if self.theme == "black" {
            [0; 3]
        } else {
            tint(&self.colors.card, window, [r, g, b, 255])
        };
        let [r, g, b] = if dark { [255; 3] } else { [0; 3] };
        let overlay = |key, alpha| tint(key, card, [r, g, b, alpha]);
        let accent = self.accent();
        let [ar, ag, ab] = accent.map(u32::from);
        let accent_ink = if ar * 21 + ag * 72 + ab * 7 > 13700 {
            0
        } else {
            255
        };
        ChromeColors {
            window,
            card,
            text: overlay(&self.colors.text, 240),
            muted: overlay(&self.colors.text_secondary, 176),
            accent,
            accent_text: tint(
                &self.colors.accent_text,
                accent,
                [accent_ink, accent_ink, accent_ink, 255],
            ),
            danger: hex_rgb(&self.colors.danger).unwrap_or(if dark {
                [255, 153, 164]
            } else {
                [196, 43, 28]
            }),
        }
    }

    pub fn dark(&self) -> bool {
        self.theme != "light"
    }
    pub fn surface(&self) -> [u8; 3] {
        hex_rgb(&self.colors.window).unwrap_or(match self.theme.as_str() {
            "black" => [0; 3],
            "light" => [250; 3],
            _ => [32; 3],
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
            .unwrap_or(if self.dark() {
                [96, 205, 255]
            } else {
                [0, 103, 192]
            })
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
        let preferences = self.glass();
        rf_glass::set_look(rf_glass::LookParams {
            frost: preferences.frost.into(),
            tint: preferences.tint.into(),
            refraction: preferences.refraction.into(),
            saturation: preferences.saturation.into(),
        });
    }

    pub fn glass(&self) -> GlassAppearance {
        self.glass.unwrap_or_default()
    }

    pub fn glass_alpha(&self) -> u8 {
        let surface = self.glass().surface.min(100);
        1 + (u16::from(surface) * 144 / 100) as u8
    }
}

pub struct LookFile {
    path: Option<PathBuf>,
    stamp: Option<SystemTime>,
    fallback_language: String,
}

impl LookFile {
    pub fn new() -> Self {
        let path = std::env::var_os("RUSTYFILES_LOOK")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("RUSTYFILES_CONFIG_DIR")
                    .filter(|path| !path.is_empty())
                    .map(|path| PathBuf::from(path).join("addons").join("look.json"))
            })
            .or_else(|| {
                let exe = std::env::current_exe().ok()?;
                let addon = exe.parent()?.parent()?;
                addon
                    .join("installed.json")
                    .is_file()
                    .then(|| addon.parent().map(|root| root.join("look.json")))
                    .flatten()
            })
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA").map(|path| {
                    PathBuf::from(path)
                        .join("rustyfiles-addons")
                        .join("look.json")
                })
            });
        Self {
            path,
            stamp: None,
            fallback_language: String::new(),
        }
    }

    pub fn with_language(mut self, language: String) -> Self {
        self.fallback_language = language;
        self
    }

    pub fn available(&self) -> bool {
        self.stamp.is_some()
    }

    pub fn desktop_icons_path(&self) -> Option<PathBuf> {
        self.path
            .as_ref()
            .map(|path| path.with_file_name("rustyfences-desktop-icons.json"))
    }

    pub fn refresh(&mut self) -> Option<Look> {
        let path = self.path.as_ref()?;
        let stamp = fs::metadata(path).ok()?.modified().ok()?;
        if self.stamp == Some(stamp) {
            return None;
        }
        let mut look: Look =
            serde_json::from_reader(BufReader::new(File::open(path).ok()?)).ok()?;
        if look.language.is_empty() {
            look.language.clone_from(&self.fallback_language);
        }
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

#[cfg(test)]
mod look_tests {
    use super::*;

    #[test]
    fn following_rustyfiles_keeps_profile_colors_type_and_glass_parameters() {
        let host: Look = serde_json::from_str(
            r##"{
            "version": 1, "theme": "light", "material": "glass", "font": "Inter",
            "text_percent": 115, "accent": "#925000", "compact_menus": true, "animations": false,
            "language": "pl-PL",
            "colors": {"window":"#EEE8E0", "card":"#FF000080", "hover":"#00000020"},
            "glass": {"frost":72,"tint":43,"refraction":29,"saturation":47,"surface":81}
        }"##,
        )
        .unwrap();
        let followed = host.resolved(&Appearance::default());
        assert_eq!(followed.material(Material::Host), Material::LiquidGlass);
        assert_eq!(followed.accent(), [146, 80, 0]);
        assert_eq!(followed.chrome().card, [247, 116, 112]);
        assert_eq!(followed.font, "Inter");
        assert_eq!(followed.locale().code(), "pl-PL");
        assert_eq!(followed.text_percent, 115);
        assert!(followed.compact_menus);
        assert!(!followed.animations());
        assert_eq!(followed.glass().refraction, 29);
        assert_eq!(followed.glass().surface, 81);

        let customized = host.resolved(&Appearance {
            theme: Theme::Black,
            language: Some("de-DE".into()),
            accent: Some([50, 180, 90]),
            glass: Some(GlassAppearance::default()),
            ..Appearance::default()
        });
        assert_eq!(customized.chrome().window, [0; 3]);
        assert_eq!(customized.font, followed.font);
        assert_eq!(customized.locale().code(), "de-DE");
        assert_eq!(customized.accent(), [50, 180, 90]);
        assert_eq!(customized.glass().frost, 52);
    }
}

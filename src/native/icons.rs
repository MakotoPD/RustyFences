use super::system::{color, wide};
use rustyfences::layout::{Bounds, Icon};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON};
use windows::core::PCWSTR;

struct FileIcon(isize);

impl Drop for FileIcon {
    fn drop(&mut self) {
        // SAFETY: SHGetFileInfoW transfers ownership of this HICON, which we release once.
        unsafe {
            let _ = DestroyIcon(HICON(self.0 as *mut _));
        }
    }
}

struct Cache {
    pending: Sender<PathBuf>,
    completed: Receiver<(PathBuf, Option<FileIcon>)>,
    icons: HashMap<PathBuf, Option<FileIcon>>,
}

impl Cache {
    fn new() -> Self {
        let (pending, work) = mpsc::channel::<PathBuf>();
        let (done, completed) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: This worker owns its COM apartment, with no UI thread dependencies.
            if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                return;
            }
            for path in work {
                let name = wide(&path);
                let mut info = SHFILEINFOW::default();
                // SAFETY: The path is null-terminated, and info is writable for the supplied size.
                let icon = unsafe {
                    SHGetFileInfoW(
                        PCWSTR(name.as_ptr()),
                        FILE_FLAGS_AND_ATTRIBUTES(0),
                        Some(&mut info),
                        size_of::<SHFILEINFOW>() as u32,
                        SHGFI_ICON | SHGFI_SMALLICON,
                    )
                };
                let icon = (icon != 0 && !info.hIcon.is_invalid())
                    .then(|| FileIcon(info.hIcon.0 as isize));
                if done.send((path, icon)).is_err() {
                    break;
                }
            }
            // SAFETY: Balance the successful COM initialization on this worker.
            unsafe {
                CoUninitialize();
            }
        });
        Self {
            pending,
            completed,
            icons: HashMap::new(),
        }
    }
}

thread_local! {
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
}

pub fn collect() -> bool {
    CACHE.with_borrow_mut(|cache| {
        let Some(cache) = cache else { return false };
        let mut changed = false;
        for (path, icon) in cache.completed.try_iter() {
            if let Some(entry) = cache.icons.get_mut(&path) {
                changed |= icon.is_some();
                *entry = icon;
            }
        }
        changed
    })
}

pub fn draw_file(dc: HDC, area: Bounds, path: &Path, ink: [u8; 3]) {
    let drawn = CACHE.with_borrow_mut(|cache| {
        let cache = cache.get_or_insert_with(Cache::new);
        if cache.icons.len() >= 2048 && !cache.icons.contains_key(path) {
            cache.icons.clear();
        }
        let entry = cache.icons.entry(path.to_owned()).or_insert_with(|| {
            let _ = cache.pending.send(path.to_owned());
            None
        });
        let Some(icon) = entry.as_ref() else {
            return false;
        };
        // SAFETY: The HICON is retained by the cache for the call, and dc is the active paint DC.
        unsafe {
            DrawIconEx(
                dc,
                area.x,
                area.y,
                HICON(icon.0 as *mut _),
                area.width as i32,
                area.height as i32,
                0,
                None,
                DI_NORMAL,
            )
            .is_ok()
        }
    });
    if !drawn {
        draw_symbol(
            dc,
            area,
            ink,
            &[
                &[(5, 2), (14, 2), (19, 7), (19, 22), (5, 22), (5, 2)],
                &[(14, 2), (14, 7), (19, 7)],
            ],
        );
    }
}

pub fn draw_preset(dc: HDC, area: Bounds, icon: Icon, ink: [u8; 3]) {
    let strokes: &[&[(i32, i32)]] = match icon {
        Icon::Grid => &[
            &[(3, 3), (10, 3), (10, 10), (3, 10), (3, 3)],
            &[(14, 3), (21, 3), (21, 10), (14, 10), (14, 3)],
            &[(3, 14), (10, 14), (10, 21), (3, 21), (3, 14)],
            &[(14, 14), (21, 14), (21, 21), (14, 21), (14, 14)],
        ],
        Icon::Folder => &[&[(3, 5), (9, 5), (12, 8), (21, 8), (21, 19), (3, 19), (3, 5)]],
        Icon::Star => &[&[
            (12, 2),
            (15, 9),
            (22, 10),
            (17, 15),
            (18, 22),
            (12, 18),
            (6, 22),
            (7, 15),
            (2, 10),
            (9, 9),
            (12, 2),
        ]],
        Icon::Work => &[
            &[(3, 8), (21, 8), (21, 20), (3, 20), (3, 8)],
            &[(8, 8), (8, 4), (16, 4), (16, 8)],
            &[(3, 13), (21, 13)],
            &[(12, 13), (12, 15)],
        ],
        Icon::Archive => &[
            &[(3, 4), (21, 4), (21, 9), (3, 9), (3, 4)],
            &[(5, 9), (5, 20), (19, 20), (19, 9)],
            &[(10, 13), (14, 13)],
        ],
        Icon::Music => &[
            &[(9, 18), (9, 5), (20, 3), (20, 16)],
            &[(9, 8), (20, 6)],
            &[
                (9, 17),
                (7, 16),
                (4, 17),
                (3, 20),
                (6, 21),
                (9, 19),
                (9, 17),
            ],
            &[
                (20, 15),
                (18, 14),
                (15, 15),
                (14, 18),
                (17, 19),
                (20, 17),
                (20, 15),
            ],
        ],
    };
    draw_symbol(dc, area, ink, strokes);
}

pub fn draw_grip(dc: HDC, area: Bounds, ink: [u8; 3]) {
    draw_symbol(dc, area, ink, &[&[(5, 20), (20, 5)], &[(13, 20), (20, 13)]]);
}

fn draw_symbol(dc: HDC, area: Bounds, ink: [u8; 3], strokes: &[&[(i32, i32)]]) {
    // SAFETY: The temporary pen is selected only during painting and is restored and released
    // before leaving. Polyline copies the points from its length-bounded slice.
    unsafe {
        let pen = CreatePen(PS_SOLID, (area.width / 12).max(1) as i32, color(ink));
        if pen.is_invalid() {
            return;
        }
        let previous = SelectObject(dc, pen.into());
        for stroke in strokes {
            let points: Vec<_> = stroke
                .iter()
                .map(|&(x, y)| POINT {
                    x: area.x + x * area.width as i32 / 24,
                    y: area.y + y * area.height as i32 / 24,
                })
                .collect();
            let _ = Polyline(dc, &points);
        }
        SelectObject(dc, previous);
        let _ = DeleteObject(pen.into());
    }
}

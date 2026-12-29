//! Adapted from PecoFence (Apache-2.0), crates/platform/src/shell.rs and
//! crates/app/src/icons.rs. RustyFences composites original icons and thumbnails
//! into its layered windows with premultiplied alpha.

use super::system::wide;
use rustyfences::layout::Bounds;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{GENERIC_READ, SIZE};
use windows::Win32::Graphics::{Gdi::*, Imaging::*};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES,
};
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{Interface, PCWSTR};

pub(super) struct Image {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    path: PathBuf,
    size: u32,
    picture: bool,
}

struct Cache {
    jobs: async_channel::Sender<(u64, Key)>,
    results: Receiver<(u64, Key, Option<Image>)>,
    entries: HashMap<Key, Entry>,
    bytes: usize,
    sequence: u64,
    next_retry: Option<Instant>,
}

struct Entry {
    job: Option<u64>,
    last_used: u64,
    image: Option<Rc<Image>>,
    attempts: u8,
    retry_at: Option<Instant>,
}

const QUEUE_LIMIT: usize = 64;
const CACHE_LIMIT: usize = 2048;
const IMAGE_BUDGET: usize = 32 * 1024 * 1024;
const MAX_ATTEMPTS: u8 = 3;

impl Cache {
    fn new() -> Self {
        let (jobs, work) = async_channel::bounded::<(u64, Key)>(QUEUE_LIMIT);
        let (complete, results) = mpsc::sync_channel(QUEUE_LIMIT);
        for _ in 0..2 {
            let (work, complete) = (work.clone(), complete.clone());
            std::thread::spawn(move || {
                // SAFETY: Each worker initializes and releases its own COM apartment.
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                    return;
                }
                while let Ok((id, key)) = work.recv_blocking() {
                    let image = shell_image(&key.path, key.size, !key.picture).ok();
                    if complete.send((id, key, image)).is_err() {
                        break;
                    }
                }
                // SAFETY: Balance the successful initialization above.
                unsafe { CoUninitialize() };
            });
        }
        Self {
            jobs,
            results,
            entries: HashMap::new(),
            bytes: 0,
            sequence: 0,
            next_retry: None,
        }
    }

    fn trim(&mut self) {
        if self.entries.len() < CACHE_LIMIT && self.bytes <= IMAGE_BUDGET {
            return;
        }
        let mut oldest: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.job.is_none())
            .map(|(key, entry)| (entry.last_used, key.clone()))
            .collect();
        oldest.sort_unstable_by_key(|(access, _)| *access);
        for (_, key) in oldest {
            if self.entries.len() <= CACHE_LIMIT * 7 / 8 && self.bytes <= IMAGE_BUDGET * 7 / 8 {
                break;
            }
            if let Some(image) = self.entries.remove(&key).and_then(|entry| entry.image) {
                self.bytes -= image.bgra.len();
            }
        }
    }

    fn finish(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for (id, key, result) in self.results.try_iter() {
            if let Some(entry) = self
                .entries
                .get_mut(&key)
                .filter(|entry| entry.job == Some(id))
            {
                entry.job = None;
                self.bytes += result.as_ref().map_or(0, |image| image.bgra.len());
                entry.image = result.map(Rc::new);
                if entry.image.is_none() && entry.attempts < MAX_ATTEMPTS {
                    let delay = if entry.attempts == 1 { 1 } else { 4 };
                    let retry = now + Duration::from_secs(delay);
                    entry.retry_at = Some(retry);
                    self.next_retry = Some(self.next_retry.map_or(retry, |next| next.min(retry)));
                }
                changed = true;
            }
        }
        if self.next_retry.is_some_and(|retry| retry <= now) {
            self.next_retry = None;
            for entry in self.entries.values_mut() {
                if let Some(retry) = entry.retry_at {
                    if retry <= now {
                        entry.retry_at = None;
                        changed = true;
                    } else {
                        self.next_retry =
                            Some(self.next_retry.map_or(retry, |next| next.min(retry)));
                    }
                }
            }
        }
        self.trim();
        changed
    }
}

thread_local! {
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
}

pub fn collect() -> bool {
    CACHE.with_borrow_mut(|cache| {
        cache
            .as_mut()
            .is_some_and(|cache| cache.finish(Instant::now()))
    })
}

pub fn invalidate(paths: &[PathBuf]) -> bool {
    CACHE.with_borrow_mut(|cache| {
        let Some(cache) = cache.as_mut() else {
            return false;
        };
        let paths: HashSet<_> = paths
            .iter()
            .map(|path| super::paths::comparison(path))
            .collect();
        let size = cache.entries.len();
        cache.entries.retain(|key, entry| {
            if paths.contains(&super::paths::comparison(&key.path)) {
                if let Some(image) = &entry.image {
                    cache.bytes -= image.bgra.len();
                }
                false
            } else {
                true
            }
        });
        cache.entries.len() != size
    })
}

pub fn preload(path: &Path, size: u32, picture: bool) {
    let _ = image(path, size, picture);
}

fn image(path: &Path, size: u32, picture: bool) -> Option<Rc<Image>> {
    if size == 0 {
        return None;
    }
    CACHE.with_borrow_mut(|cache| {
        let cache = cache.get_or_insert_with(Cache::new);
        let key = Key {
            path: path.to_owned(),
            size,
            picture,
        };
        cache.sequence += 1;
        let sequence = cache.sequence;
        if let Some(entry) = cache.entries.get_mut(&key) {
            entry.last_used = sequence;
            if entry.image.is_none()
                && entry.job.is_none()
                && entry.retry_at.is_none()
                && entry.attempts < MAX_ATTEMPTS
                && cache.jobs.try_send((sequence, key)).is_ok()
            {
                entry.job = Some(sequence);
                entry.attempts += 1;
            }
            return entry.image.clone();
        }
        if cache.jobs.try_send((sequence, key.clone())).is_ok() {
            cache.entries.insert(
                key,
                Entry {
                    job: Some(sequence),
                    last_used: sequence,
                    image: None,
                    attempts: 1,
                    retry_at: None,
                },
            );
        }
        None
    })
}

pub fn thumbnail(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        [
            "png", "jpg", "jpeg", "gif", "bmp", "webp", "heic", "heif", "avif", "tif", "tiff",
            "svg", "pdf",
        ]
        .iter()
        .any(|kind| ext.eq_ignore_ascii_case(kind))
    })
}

fn shell_image(path: &Path, size: u32, icon_only: bool) -> windows::core::Result<Image> {
    let name = wide(path);
    // SAFETY: The worker has COM initialized. The shell copies or uses the live, terminated
    // path during the call, and the bitmap and icon handles below are released after conversion.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ico") || ext.eq_ignore_ascii_case("exe"))
            && let Some(image) = icon_file_image(&factory, path, 0, size)
        {
            return Ok(image);
        }
        if let Some((source, index)) = shortcut_icon(path, &name)
            && let Some(image) = icon_file_image(&factory, &source, index, size)
        {
            return Ok(image);
        }
        let data = SIZE {
            cx: size as i32,
            cy: size as i32,
        };
        use std::os::windows::fs::MetadataExt;
        const NOT_HERE: u32 = 0x0044_1000;
        let metadata = std::fs::metadata(path).ok();
        let is_local = metadata
            .as_ref()
            .is_some_and(|metadata| metadata.file_attributes() & NOT_HERE == 0);
        let item = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(
            PCWSTR(name.as_ptr()),
            None,
        );
        let convert = |bitmap: HBITMAP| {
            let result = factory
                .CreateBitmapFromHBITMAP(
                    bitmap,
                    HPALETTE::default(),
                    WICBitmapUsePremultipliedAlpha,
                )
                .and_then(|bitmap| wic_to_bgra(&factory, bitmap.cast()?, size));
            let _ = DeleteObject(bitmap.into());
            result
        };
        if !icon_only && is_local {
            if let Ok(item) = &item
                && let Ok(bitmap) = item.GetImage(data, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY)
                && let Ok(thumb) = convert(bitmap)
            {
                return Ok(thumb);
            }
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            {
                if let Some(thumb) = super::pdf_thumbnail::read(path, size.min(256)) {
                    return Ok(thumb);
                }
            } else if let Ok(decoder) = factory.CreateDecoderFromFilename(
                PCWSTR(name.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            ) && let Ok(frame) = decoder.GetFrame(0)
                && let Ok(image) = frame
                    .cast()
                    .and_then(|source| wic_to_bgra(&factory, source, size))
            {
                return Ok(image);
            }
        }
        if let Ok(item) = item
            && let Ok(bitmap) = item.GetImage(data, SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY)
            && let Ok(icon) = convert(bitmap)
        {
            return Ok(icon);
        }
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(name.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON,
        );
        if ok != 0
            && !info.hIcon.is_invalid()
            && let Ok(image) = icon_to_image(&factory, info.hIcon, size)
        {
            return Ok(image);
        }
        let attributes = if metadata.is_some_and(|metadata| metadata.is_dir()) {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(name.as_ptr()),
            attributes,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_USEFILEATTRIBUTES,
        );
        if ok == 0 || info.hIcon.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        icon_to_image(&factory, info.hIcon, size)
    }
}

// PecoFence reads an Internet shortcut's IconFile before asking the shell, so Steam
// shortcuts still show their original icon when Windows has no larger copy cached.
fn shortcut_icon(path: &Path, name: &[u16]) -> Option<(PathBuf, i32)> {
    let ext = path.extension()?;
    if ext.eq_ignore_ascii_case("url") {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(32_768)
            .read_to_end(&mut bytes)
            .ok()?;
        let text = if let Some(bytes) = bytes.strip_prefix(&[0xFF, 0xFE]) {
            String::from_utf16_lossy(
                &bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| u16::from_le_bytes(*b))
                    .collect::<Vec<_>>(),
            )
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let mut icon = None;
        let mut index = 0;
        for line in text.lines() {
            let Some((key, value)) = line.trim().split_once('=') else {
                continue;
            };
            if key.eq_ignore_ascii_case("IconFile") && !value.trim().is_empty() {
                icon = Some(PathBuf::from(value.trim()));
            } else if key.eq_ignore_ascii_case("IconIndex") {
                index = value.trim().parse().unwrap_or_default();
            }
        }
        return icon.map(|icon| (icon, index));
    }
    if !ext.eq_ignore_ascii_case("lnk") {
        return None;
    }
    // SAFETY: The worker owns this COM apartment. Load reads the file without resolving or
    // launching the shortcut. The wide destination buffer is writable during GetIconLocation.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(name.as_ptr()), STGM_READ).ok()?;
        let mut icon = [0; 1024];
        let mut index = 0;
        link.GetIconLocation(&mut icon, &mut index).ok()?;
        let end = icon.iter().position(|&unit| unit == 0)?;
        (end > 0).then(|| {
            (
                PathBuf::from(std::ffi::OsString::from_wide(&icon[..end])),
                index,
            )
        })
    }
}

fn icon_file_image(
    factory: &IWICImagingFactory,
    file: &Path,
    index: i32,
    size: u32,
) -> Option<Image> {
    let src = wide(file);
    // SAFETY: Both strings are null-terminated during the calls. The shell's owned HICON
    // is passed to the WIC conversion, which releases it.
    unsafe {
        let mut expanded = [0; 2048];
        let len = ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), Some(&mut expanded));
        let name = if len != 0 && len as usize <= expanded.len() {
            &expanded[..]
        } else {
            &src
        };
        let mut icon = HICON::default();
        let result = SHDefExtractIconW(
            PCWSTR(name.as_ptr()),
            index,
            0,
            Some(&mut icon),
            None,
            size.clamp(16, 256),
        );
        if result.is_err() || icon.is_invalid() {
            return None;
        }
        icon_to_image(factory, icon, size).ok()
    }
}

fn icon_to_image(
    factory: &IWICImagingFactory,
    icon: HICON,
    size: u32,
) -> windows::core::Result<Image> {
    // SAFETY: The caller transfers the shell's owned HICON. WIC completes the copy before we free it.
    unsafe {
        let result = factory
            .CreateBitmapFromHICON(icon)
            .and_then(|bitmap| wic_to_bgra(factory, bitmap.cast()?, size));
        let _ = DestroyIcon(icon);
        result
    }
}

pub(super) fn wic_to_bgra(
    factory: &IWICImagingFactory,
    mut source: IWICBitmapSource,
    max: u32,
) -> windows::core::Result<Image> {
    // SAFETY: WIC interfaces are live in this apartment. CopyPixels receives a tightly packed
    // buffer sized to the dimensions and stride of the converted image.
    unsafe {
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        let edge = width.max(height).max(1);
        if edge > max {
            width = (width * max / edge).max(1);
            height = (height * max / edge).max(1);
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&source, width, height, WICBitmapInterpolationModeFant)?;
            source = scaler.cast()?;
        }
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        let stride = width * 4;
        let mut bgra = vec![0; (stride * height) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut bgra)?;
        premultiply_if_straight(&mut bgra);
        if !bgra.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0) {
            return Err(windows::core::Error::new(
                windows::Win32::Foundation::E_FAIL,
                "Empty shell image",
            ));
        }
        Ok(Image {
            width,
            height,
            bgra,
        })
    }
}

// PecoFence: shell icon bitmaps occasionally contain straight alpha even when WIC was
// told to interpret them as premultiplied.
fn premultiply_if_straight(bgra: &mut [u8]) {
    let straight = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[0].max(p[1]).max(p[2]) > p[3]);
    if straight {
        for p in bgra.as_chunks_mut::<4>().0 {
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
}

#[derive(Default)]
pub struct Layer {
    images: Vec<PaintImage>,
    clip: Option<Bounds>,
}

struct PaintImage {
    image: Rc<Image>,
    bounds: Bounds,
    source_x: i32,
    source_y: i32,
    opacity: u8,
}

fn placeholder(size: u32, folder: bool) -> Rc<Image> {
    thread_local! {
        static IMAGES: RefCell<HashMap<(u32, bool), Rc<Image>>> = RefCell::new(HashMap::new());
    }
    let size = size.clamp(1, 384);
    IMAGES.with_borrow_mut(|images| {
        if let Some(image) = images.get(&(size, folder)) {
            return image.clone();
        }
        if images.len() >= 32 {
            images.clear();
        }
        let mut bgra = Vec::with_capacity((size * size * 4) as usize);
        let scale = size as f32 / 24.;
        let shape = |x: f32, y: f32, bounds: [f32; 4]| {
            let [left, top, right, bottom] = bounds;
            let dx = x - x.clamp(left + 1.4, right - 1.4);
            let dy = y - y.clamp(top + 1.4, bottom - 1.4);
            ((1.4 - dx.hypot(dy)) * scale + 0.5).clamp(0., 1.)
        };
        for y in 0..size {
            for x in 0..size {
                let (x, y) = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                let (rgb, coverage) = if folder {
                    let body = shape(x, y, [2., 7., 22., 20.]);
                    let tab = shape(x, y, [2., 5., 12., 12.]);
                    ([210., 176., 99.], body.max(tab))
                } else {
                    ([174., 187., 207.], shape(x, y, [5., 2.5, 19., 21.5]))
                };
                let [r, g, b] = rgb.map(|channel| (channel * coverage).round() as u8);
                bgra.extend_from_slice(&[b, g, r, (255. * coverage).round() as u8]);
            }
        }
        let icon = Rc::new(Image {
            width: size,
            height: size,
            bgra,
        });
        images.insert((size, folder), icon.clone());
        icon
    })
}

impl Layer {
    pub fn clip_to(&mut self, bounds: Bounds) {
        self.clip = Some(bounds);
    }

    pub fn add(&mut self, area: Bounds, path: &Path, picture: bool) {
        self.add_with_opacity(area, path, picture, 255);
    }

    pub fn add_with_opacity(&mut self, area: Bounds, path: &Path, picture: bool, opacity: u8) {
        if let Some(image) = image(path, area.width.min(area.height), picture) {
            self.push(area, image, opacity);
        }
    }

    pub fn add_item(
        &mut self,
        area: Bounds,
        path: &Path,
        picture: bool,
        folder: bool,
        opacity: u8,
    ) {
        let size = area.width.min(area.height);
        if size > 0 {
            let image = image(path, size, picture).unwrap_or_else(|| placeholder(size, folder));
            self.push(area, image, opacity);
        }
    }

    fn push(&mut self, area: Bounds, image: Rc<Image>, opacity: u8) {
        let x = area.x + (area.width - image.width) as i32 / 2;
        let y = area.y + (area.height - image.height) as i32 / 2;
        let mut bounds = Bounds {
            x,
            y,
            width: image.width,
            height: image.height,
        };
        if let Some(clip) = self.clip {
            let right = bounds.right().min(clip.right());
            let bottom = bounds.bottom().min(clip.bottom());
            bounds.x = x.max(clip.x);
            bounds.y = y.max(clip.y);
            if bounds.x >= right || bounds.y >= bottom {
                return;
            }
            bounds.width = (right - bounds.x) as u32;
            bounds.height = (bottom - bounds.y) as u32;
        }
        self.images.push(PaintImage {
            image,
            bounds,
            source_x: bounds.x - x,
            source_y: bounds.y - y,
            opacity,
        });
    }

    pub fn blend(self, canvas: &mut [u32], width: usize, height: usize) {
        for PaintImage {
            bounds,
            image,
            source_x,
            source_y,
            opacity,
        } in self.images
        {
            for iy in 0..bounds.height as i32 {
                let dy = bounds.y + iy;
                if dy < 0 || dy as usize >= height {
                    continue;
                }
                for ix in 0..bounds.width as i32 {
                    let dx = bounds.x + ix;
                    if dx < 0 || dx as usize >= width {
                        continue;
                    }
                    let source = (((source_y + iy) as usize * image.width as usize)
                        + (source_x + ix) as usize)
                        * 4;
                    let target = &mut canvas[dy as usize * width + dx as usize];
                    let pixel = &image.bgra[source..source + 4];
                    let old = target.to_le_bytes();
                    let channel = |i| {
                        if opacity == 255 {
                            pixel[i]
                        } else {
                            ((u16::from(pixel[i]) * u16::from(opacity) + 127) / 255) as u8
                        }
                    };
                    let keep = 255 - u16::from(channel(3));
                    *target = u32::from_le_bytes(std::array::from_fn(|i| {
                        channel(i).saturating_add(((u16::from(old[i]) * keep + 127) / 255) as u8)
                    }));
                }
            }
        }
    }

    pub fn paint(self, target: HDC) {
        for PaintImage {
            bounds,
            image,
            source_x,
            source_y,
            opacity,
        } in self.images
        {
            // SAFETY: The temporary DIB has exactly the size of the image, and its pixels and
            // DC remain live until AlphaBlend completes. All selected objects are restored.
            unsafe {
                let dc = CreateCompatibleDC(Some(target));
                if dc.is_invalid() {
                    continue;
                }
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: image.width as i32,
                        biHeight: -(image.height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                if let Ok(bitmap) =
                    CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                {
                    if !bits.is_null() {
                        std::ptr::copy_nonoverlapping(
                            image.bgra.as_ptr(),
                            bits.cast(),
                            image.bgra.len(),
                        );
                        let old = SelectObject(dc, bitmap.into());
                        let (w, h) = (bounds.width as i32, bounds.height as i32);
                        let _ = AlphaBlend(
                            target,
                            bounds.x,
                            bounds.y,
                            w,
                            h,
                            dc,
                            source_x,
                            source_y,
                            w,
                            h,
                            BLENDFUNCTION {
                                BlendOp: AC_SRC_OVER as u8,
                                SourceConstantAlpha: opacity,
                                AlphaFormat: AC_SRC_ALPHA as u8,
                                BlendFlags: 0,
                            },
                        );
                        SelectObject(dc, old);
                    }
                    let _ = DeleteObject(bitmap.into());
                }
                let _ = DeleteDC(dc);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_cache_evicts_old_entries_without_dropping_pending_work() {
        let mut cache = Cache::new();
        let key = |number| Key {
            path: PathBuf::from(format!("fixture-{number}.png")),
            size: 96,
            picture: true,
        };
        let bitmap = Rc::new(Image {
            width: 96,
            height: 96,
            bgra: vec![0; 96 * 96 * 4],
        });
        let count = IMAGE_BUDGET / bitmap.bgra.len() + 1;
        for number in 0..count {
            cache.bytes += bitmap.bgra.len();
            cache.entries.insert(
                key(number),
                Entry {
                    job: None,
                    last_used: number as u64,
                    image: Some(bitmap.clone()),
                    attempts: 1,
                    retry_at: None,
                },
            );
        }
        cache.entries.insert(
            key(count),
            Entry {
                job: Some(1),
                last_used: 0,
                image: None,
                attempts: 1,
                retry_at: None,
            },
        );
        cache.trim();
        assert!(cache.bytes <= IMAGE_BUDGET);
        assert!(!cache.entries.contains_key(&key(0)));
        assert!(cache.entries.contains_key(&key(count - 1)));
        assert_eq!(cache.entries[&key(count)].job, Some(1));
    }

    #[test]
    fn shell_returns_an_original_icon_with_transparent_pixels() {
        let result = std::thread::spawn(|| {
            // SAFETY: No COM objects exist yet on this fresh thread. Balance its initialization
            // after the shell image and WIC interface have been returned and released.
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            }
            let icon = shell_image(
                Path::new(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/assets/rustyfences.ico"
                )),
                38,
                true,
            );
            // SAFETY: Balance the successful call above.
            unsafe {
                CoUninitialize();
            }
            icon
        })
        .join()
        .unwrap()
        .unwrap();
        assert!(result.width <= 38 && result.height <= 38);
        assert!(
            result
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] == 0)
        );
        assert!(
            result
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0 && pixel[2] > pixel[0])
        );
    }

    #[test]
    fn a_missing_icon_has_a_placeholder_and_transient_failures_are_retried() {
        let path = PathBuf::from("C:\\missing-rustyfences-test-folder");
        let mut layer = Layer::default();
        let area = Bounds {
            x: 0,
            y: 0,
            width: 24,
            height: 24,
        };
        layer.add_item(area, &path, false, true, 255);
        assert_eq!(layer.images.len(), 1);
        assert!(
            layer.images[0]
                .image
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0)
        );

        let (jobs, _) = async_channel::bounded(1);
        let (complete, results) = mpsc::channel();
        let key = Key {
            path,
            size: 24,
            picture: false,
        };
        let mut cache = Cache {
            jobs,
            results,
            bytes: 0,
            sequence: 1,
            next_retry: None,
            entries: HashMap::from([(
                key.clone(),
                Entry {
                    job: Some(1),
                    last_used: 1,
                    image: None,
                    attempts: 1,
                    retry_at: None,
                },
            )]),
        };
        let now = Instant::now();
        complete.send((1, key.clone(), None)).unwrap();
        assert!(cache.finish(now));
        assert!(cache.entries[&key].retry_at.is_some());
        assert!(!cache.finish(now + Duration::from_millis(500)));
        assert!(cache.finish(now + Duration::from_secs(1)));
        assert!(cache.entries[&key].retry_at.is_none());
    }

    #[test]
    fn image_thumbnail_contains_the_pixels_of_the_file() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/rustyfences.png"
        ));
        assert!(thumbnail(path));
        let result = std::thread::spawn(|| {
            // SAFETY: This fresh worker owns and balances its COM apartment.
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            }
            let image = shell_image(path, 48, false);
            // SAFETY: The WIC interfaces are released and this balances COM initialization.
            unsafe {
                CoUninitialize();
            }
            image
        })
        .join()
        .unwrap()
        .unwrap();
        assert_eq!((result.width, result.height), (48, 48));
        assert!(
            result
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 240
                    && pixel[2] > 180
                    && pixel[0] < 48
                    && pixel[2] > pixel[1])
        );
    }
}

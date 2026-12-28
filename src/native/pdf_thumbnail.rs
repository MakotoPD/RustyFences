//! RustyFiles' MIT-licensed Windows.Data.Pdf thumbnail approach, isolated in a
//! short-lived worker so a PDF renderer or graphics driver cannot hold the add-on open.

use super::icons::{Image, wic_to_bgra};
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::{StorageFile, Streams::InMemoryRandomAccessStream};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, GetCurrentProcess, TerminateProcess};
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use windows::core::{HSTRING, Interface};

pub(super) fn read(path: &Path, size: u32) -> Option<Image> {
    let exe = std::env::current_exe().ok()?;
    let mut child = Command::new(exe)
        .arg("--pdf-thumbnail")
        .arg(path)
        .arg(size.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .ok()?;
    let pipe = child.stdout.take()?;
    let read = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take((8 + size * size * 4) as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(8);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let bytes = read.join().ok()??;
    if !ok {
        return None;
    }
    let width = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
    let height = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    if width == 0
        || height == 0
        || width > size
        || height > size
        || bytes.len() != (8 + width * height * 4) as usize
    {
        return None;
    }
    Some(Image {
        width,
        height,
        bgra: bytes[8..].to_vec(),
    })
}

pub fn run(path: &OsStr, size: &OsStr) -> ! {
    let size = size
        .to_str()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|size| (1..=256).contains(size));
    let code = if size.and_then(|size| write_page(path, size)).is_some() {
        0
    } else {
        1
    };
    // SAFETY: This subcommand has no desktop windows or user data to save. Its output pipe
    // is flushed and all handles we used are released. As in RustyFiles, skip the PDF DLL's
    // shutdown path, which can deadlock in a graphics driver while the process is exiting.
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code as u32);
    }
    std::process::exit(code);
}

fn write_page(path: &OsStr, size: u32) -> Option<()> {
    // SAFETY: The helper initializes COM on its own main thread before rendering.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
    }
    let result = page(path, size);
    // SAFETY: Balance the successful initialization once all WinRT and WIC objects were released.
    unsafe {
        CoUninitialize();
    }
    let mut out = std::io::stdout().lock();
    let image = result.ok()?;
    out.write_all(&image.width.to_le_bytes()).ok()?;
    out.write_all(&image.height.to_le_bytes()).ok()?;
    out.write_all(&image.bgra).ok()?;
    out.flush().ok()
}

fn page(path: &OsStr, size: u32) -> windows::core::Result<Image> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let document = PdfDocument::LoadFromFileAsync(&file)?.join()?;
    let page = document.GetPage(0)?;
    let dimensions = page.Size()?;
    let scale = size as f32 / dimensions.Width.max(dimensions.Height).max(1.);
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth((dimensions.Width * scale).round().max(1.) as u32)?;
    options.SetDestinationHeight((dimensions.Height * scale).round().max(1.) as u32)?;
    let stream = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&stream, &options)?
        .join()?;
    stream.Seek(0)?;
    // SAFETY: The WinRT stream and the COM adapter stay alive while WIC decodes the rendered
    // first page. WIC owns the result and copies its premultiplied pixels into an Image.
    unsafe {
        let istream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = wic.CreateDecoderFromStream(
            &istream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        wic_to_bgra(&wic, decoder.GetFrame(0)?.cast()?, size)
    }
}

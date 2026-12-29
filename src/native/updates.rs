//! Portable package updates. RustyFiles owns the version of catalog installations.

mod http;
#[cfg(test)]
mod tests;

use super::system;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{self, Command, ExitCode, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::core::{PCWSTR, w};

const REPO: &str = "/repos/MakotoPD/RustyFences/releases/latest";
const DOWNLOADS: &str = "/MakotoPD/RustyFences/releases/download";
const EXE: &str = "rustyfences.exe";
const MARKER: &str = "rustyfences-portable.json";
const STAGE: &str = ".rustyfences-update";
const HELPER: &str = "apply.exe";
const NEXT: &str = "next.exe";
const READY: &str = "ready.json";
const CHECKED: &str = "last-check";
const MAX_EXE: u64 = 128 * 1024 * 1024;
const MAX_METADATA: u64 = 1024 * 1024;
const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(60 * 60);

type Version = [u64; 3];

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
struct Fingerprint {
    size: u64,
    sha256: [u8; 32],
}

#[derive(Deserialize, Serialize)]
struct Pending {
    from: Version,
    to: Version,
    installed: Fingerprint,
    download: Fingerprint,
}

struct Download {
    path: String,
    version: Version,
    fingerprint: Fingerprint,
}

fn version(text: &str) -> Option<Version> {
    let mut parts = text.split('.');
    let mut version = [0; 3];
    for number in &mut version {
        let part = parts.next()?;
        if !part.bytes().all(|byte| byte.is_ascii_digit())
            || part.len() > 1 && part.starts_with('0')
        {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(version)
}

fn installed_version() -> Version {
    version(env!("CARGO_PKG_VERSION")).expect("RustyFences uses numeric release versions")
}

fn sha256(text: &str) -> Option<[u8; 32]> {
    let text = text.strip_prefix("sha256:")?;
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(digest)
}

fn available(release: Release, current: Version, arch: &str) -> Option<Download> {
    let tag = release.tag_name;
    let number = tag.strip_prefix('v')?;
    let version = version(number)?;
    if release.draft || release.prerelease || version <= current {
        return None;
    }
    let name = format!("rustyfences-{number}-{arch}-update.exe");
    let mut candidates = release
        .assets
        .into_iter()
        .filter(|asset| asset.name == name);
    let asset = candidates.next()?;
    if candidates.next().is_some()
        || asset.state != "uploaded"
        || !(1..=MAX_EXE).contains(&asset.size)
    {
        return None;
    }
    Some(Download {
        path: format!("{DOWNLOADS}/{tag}/{name}"),
        version,
        fingerprint: Fingerprint {
            size: asset.size,
            sha256: sha256(asset.digest.as_deref()?)?,
        },
    })
}

fn architecture() -> (&'static str, u16) {
    if cfg!(target_arch = "aarch64") {
        ("arm64", 0xaa64)
    } else {
        ("x64", 0x8664)
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn regular(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.is_file() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
}

fn read_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    if !regular(&file.metadata()?) {
        return Err(invalid("Expected an ordinary update file."));
    }
    Ok(file)
}

fn fingerprint(path: &Path) -> io::Result<Fingerprint> {
    let mut file = read_file(path)?.take(MAX_EXE + 1);
    let mut digest = Sha256::new();
    let mut buffer = [0; 32 * 1024];
    let mut size = 0;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
        size += count as u64;
    }
    if size > MAX_EXE {
        return Err(invalid("Update binary exceeds the size limit."));
    }
    Ok(Fingerprint {
        size,
        sha256: digest.finalize().into(),
    })
}

fn verify_binary(path: &Path, expected: &Fingerprint) -> io::Result<()> {
    if fingerprint(path)? != *expected {
        return Err(invalid(
            "Update binary differs from its expected size or SHA-256.",
        ));
    }
    let mut file = read_file(path)?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos)?;
    let pe_offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    file.seek(SeekFrom::Start(u64::from(pe_offset)))?;
    let mut header = [0; 6];
    file.read_exact(&mut header)?;
    if &dos[..2] != b"MZ"
        || &header[..4] != b"PE\0\0"
        || u16::from_le_bytes([header[4], header[5]]) != architecture().1
    {
        return Err(invalid("Update binary has the wrong Windows architecture."));
    }
    Ok(())
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn create(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[derive(Clone)]
struct Install {
    exe: PathBuf,
    stage: PathBuf,
}

impl Install {
    fn portable(exe: PathBuf) -> Option<Self> {
        let dir = exe.parent()?;
        if !exe.file_name()?.eq_ignore_ascii_case(EXE)
            || !regular(&fs::symlink_metadata(&exe).ok()?)
            || read_file(&dir.join(MARKER)).is_err()
            || dir.parent().is_some_and(|parent| {
                parent.join("installed.json").symlink_metadata().is_ok()
                    || parent
                        .parent()
                        .and_then(Path::file_name)
                        .is_some_and(|name| {
                            name.eq_ignore_ascii_case("addons")
                                || name.eq_ignore_ascii_case("rustyfiles-addons")
                        })
            })
        {
            return None;
        }
        let dir = dir.canonicalize().ok()?;
        Some(Self {
            exe: dir.join(EXE),
            stage: dir.join(STAGE),
        })
    }

    fn lock(&self) -> io::Result<File> {
        use std::os::windows::fs::MetadataExt;
        match fs::create_dir(&self.stage) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let directory = fs::symlink_metadata(&self.stage)?;
        if !directory.is_dir() || directory.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        {
            return Err(invalid(
                "The update directory must be an ordinary directory.",
            ));
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(self.stage.join("lock"))?;
        if !regular(&lock.metadata()?) {
            return Err(invalid("The update lock must be an ordinary file."));
        }
        Ok(lock)
    }

    fn pending(&self) -> Option<Pending> {
        let pending: Pending =
            serde_json::from_reader(read_file(&self.stage.join(READY)).ok()?.take(4096)).ok()?;
        (pending.from == installed_version()
            && pending.to > pending.from
            && [(&pending.download, NEXT), (&pending.installed, HELPER)]
                .into_iter()
                .all(|(expected, name)| {
                    read_file(&self.stage.join(name))
                        .and_then(|file| file.metadata())
                        .is_ok_and(|metadata| metadata.len() == expected.size)
                }))
        .then_some(pending)
    }

    fn prepare(&self, download: Download, response: &mut dyn Read) -> io::Result<()> {
        let next = self.stage.join(NEXT);
        let mut file = create(&next)?;
        io::copy(&mut response.take(download.fingerprint.size + 1), &mut file)?;
        file.sync_all()?;
        drop(file);
        verify_binary(&next, &download.fingerprint)?;

        let helper = self.stage.join(HELPER);
        let mut file = create(&helper)?;
        io::copy(&mut read_file(&self.exe)?, &mut file)?;
        file.sync_all()?;
        drop(file);
        let ready = create(&self.stage.join(READY))?;
        serde_json::to_writer(
            &ready,
            &Pending {
                from: installed_version(),
                to: download.version,
                installed: fingerprint(&helper)?,
                download: download.fingerprint,
            },
        )?;
        ready.sync_all()
    }

    fn check(&self) -> io::Result<()> {
        let _lock = self.lock()?;
        if self.pending().is_some() {
            return Ok(());
        }
        for name in [READY, NEXT, HELPER] {
            remove(&self.stage.join(name))?;
        }
        let stamp = self.stage.join(CHECKED);
        if read_file(&stamp)
            .and_then(|file| file.metadata()?.modified())
            .is_ok_and(|time| time.elapsed().is_ok_and(|age| age < INTERVAL))
        {
            return Ok(());
        }

        let latest = http::get(
            w!("api.github.com"),
            REPO,
            "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n",
            |status, body| match status {
                200 => {
                    let mut contents = Vec::new();
                    body.take(MAX_METADATA + 1).read_to_end(&mut contents)?;
                    if contents.len() as u64 > MAX_METADATA {
                        return Err(invalid("GitHub release metadata exceeds the size limit."));
                    }
                    Ok(available(
                        serde_json::from_slice(&contents)?,
                        installed_version(),
                        architecture().0,
                    ))
                }
                404 => Ok(None),
                _ => Err(io::Error::other(format!(
                    "GitHub releases returned HTTP {status}"
                ))),
            },
        )?;
        if let Some(download) = latest {
            let path = download.path.clone();
            http::get(w!("github.com"), &path, "", |status, body| {
                if status != 200 {
                    return Err(io::Error::other(format!(
                        "GitHub asset returned HTTP {status}"
                    )));
                }
                self.prepare(download, body)
            })?;
        }
        remove(&stamp)?;
        create(&stamp)?;
        Ok(())
    }

    fn launch_helper(&self) -> io::Result<()> {
        if !self.stage.join(READY).is_file() {
            return Ok(());
        }
        let _lock = self.lock()?;
        if let Some(pending) = self.pending() {
            let helper = self.stage.join(HELPER);
            if fingerprint(&helper)? != pending.installed
                || fingerprint(&self.exe)? != pending.installed
            {
                remove(&self.stage.join(READY))?;
                remove(&self.stage.join(CHECKED))?;
                return Err(invalid("The installed RustyFences executable changed."));
            }
            let log = self.stage.join("apply.log");
            remove(&log)?;
            Command::new(helper)
                .arg("--apply-standalone-update")
                .arg(process::id().to_string())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(create(&log)?)
                .creation_flags(CREATE_NO_WINDOW.0)
                .spawn()?;
        }
        Ok(())
    }

    fn install_pending(&self) -> io::Result<()> {
        let _lock = self.lock()?;
        let Some(pending) = self.pending() else {
            return Ok(());
        };
        let next = self.stage.join(NEXT);
        if let Err(error) = (|| {
            if fingerprint(&self.exe)? != pending.installed {
                return Err(invalid("The installed RustyFences executable changed."));
            }
            verify_binary(&next, &pending.download)
        })() {
            remove(&self.stage.join(READY))?;
            remove(&self.stage.join(CHECKED))?;
            return Err(error);
        }
        let source = system::wide(&next);
        let target = system::wide(&self.exe);
        // SAFETY: Both strings are live and null-terminated. Both files are regular files on
        // the same volume, and the installation lock serializes updates to this executable.
        unsafe {
            MoveFileExW(
                PCWSTR(source.as_ptr()),
                PCWSTR(target.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(io::Error::other)?;
        remove(&self.stage.join(READY))
    }
}

pub(super) struct Updater {
    stop: mpsc::Sender<()>,
    install: Install,
}

impl Updater {
    pub(super) fn finish(self) {
        let _ = self.stop.send(());
        if let Err(error) = self.install.launch_helper() {
            eprintln!("RustyFences updater: {error}");
        }
    }
}

pub(super) fn start() -> Option<Updater> {
    if cfg!(debug_assertions) || std::env::var_os("RUSTYFENCES_DISABLE_UPDATES").is_some() {
        return None;
    }
    let install = Install::portable(std::env::current_exe().ok()?)?;
    let background = install.clone();
    let (stop, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("release-update".into())
        .spawn(move || {
            let mut delay = Duration::from_secs(10);
            while matches!(receiver.recv_timeout(delay), Err(RecvTimeoutError::Timeout)) {
                if let Err(error) = background.check() {
                    eprintln!("RustyFences updater: {error}");
                }
                delay = RETRY;
            }
        })
        .ok()?;
    Some(Updater { stop, install })
}

pub fn apply(pid: &OsStr) -> ExitCode {
    fn run(pid: &OsStr) -> io::Result<()> {
        let pid = pid
            .to_str()
            .and_then(|text| text.parse::<u32>().ok())
            .filter(|&pid| pid != 0)
            .ok_or_else(|| invalid("Missing updater parent process."))?;
        let helper = std::env::current_exe()?;
        let install = helper
            .parent()
            .and_then(Path::parent)
            .and_then(|dir| Install::portable(dir.join(EXE)))
            .filter(|install| {
                helper.canonicalize().ok().as_ref() == Some(&install.stage.join(HELPER))
            })
            .ok_or_else(|| invalid("The update helper must run from a portable installation."))?;
        // SAFETY: Only synchronization access to the exiting process is requested. The
        // returned handle is owned here and is closed once after waiting.
        unsafe {
            match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                Ok(handle) => {
                    let waited = WaitForSingleObject(handle, 30_000);
                    let _ = CloseHandle(handle);
                    if waited != WAIT_OBJECT_0 {
                        return Err(io::Error::other("RustyFences is still running."));
                    }
                }
                Err(error)
                    if error.code()
                        == windows::Win32::Foundation::ERROR_INVALID_PARAMETER.to_hresult() => {}
                Err(error) => return Err(io::Error::other(error)),
            }
        }
        install.install_pending()
    }

    if let Err(error) = run(pid) {
        eprintln!("RustyFences updater: {error}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

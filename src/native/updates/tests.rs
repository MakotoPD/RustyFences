use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "RustyFences-updates-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn install(&self, relative: &str) -> PathBuf {
        let dir = self.0.join(relative);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(MARKER), b"{}").unwrap();
        let exe = dir.join(EXE);
        fs::write(&exe, image(1)).unwrap();
        exe
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn image(marker: u8) -> Vec<u8> {
    let mut image = vec![0; 128];
    image[..2].copy_from_slice(b"MZ");
    image[60..64].copy_from_slice(&64u32.to_le_bytes());
    image[64..68].copy_from_slice(b"PE\0\0");
    image[68..70].copy_from_slice(&architecture().1.to_le_bytes());
    image[127] = marker;
    image
}

fn release() -> Release {
    serde_json::from_value(serde_json::json!({
        "tag_name": "v1.10.0",
        "draft": false,
        "prerelease": false,
        "assets": [{
            "name": "rustyfences-1.10.0-arm64-update.exe",
            "state": "uploaded",
            "size": 3072,
            "digest": format!("sha256:{}", "ab".repeat(32)),
            "browser_download_url": "https://example.invalid/untrusted.exe"
        }]
    }))
    .unwrap()
}

fn download(image: &[u8]) -> Download {
    let [major, minor, patch] = installed_version();
    Download {
        path: String::new(),
        version: [major, minor, patch + 1],
        fingerprint: Fingerprint {
            size: image.len() as u64,
            sha256: Sha256::digest(image).into(),
        },
    }
}

#[test]
fn selects_a_newer_stable_asset_for_the_executable_architecture() {
    let selected = available(release(), [1, 9, 0], "arm64").unwrap();
    assert_eq!(selected.version, [1, 10, 0]);
    assert_eq!(
        selected.path,
        "/MakotoPD/RustyFences/releases/download/v1.10.0/rustyfences-1.10.0-arm64-update.exe"
    );
    assert_eq!(selected.fingerprint.sha256, [0xab; 32]);
    assert!(available(release(), [1, 9, 0], "x64").is_none());
    assert!(available(release(), [1, 10, 0], "arm64").is_none());
    assert!(available(release(), [2, 0, 0], "arm64").is_none());

    let mut candidate = release();
    candidate.prerelease = true;
    assert!(available(candidate, [1, 9, 0], "arm64").is_none());
    let mut candidate = release();
    candidate.tag_name = "v1.10.0/../latest".into();
    assert!(available(candidate, [1, 9, 0], "arm64").is_none());
    let mut candidate = release();
    candidate.assets[0].digest = Some("sha256:incomplete".into());
    assert!(available(candidate, [1, 9, 0], "arm64").is_none());
}

#[test]
fn only_the_portable_installation_opts_in() {
    let scratch = Scratch::new();
    let exe = scratch.install("portable");
    assert!(Install::portable(exe.clone()).is_some());
    remove(&exe.with_file_name(MARKER)).unwrap();
    assert!(Install::portable(exe).is_none());

    let managed = scratch.install("addons/rustyfences/0.1.0");
    assert!(Install::portable(managed).is_none());
    let managed = scratch.install("host-custom-root/rustyfences/0.1.0");
    fs::write(
        managed
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("installed.json"),
        b"{}",
    )
    .unwrap();
    assert!(Install::portable(managed).is_none());
}

#[test]
fn stages_verified_data_and_retries_when_windows_keeps_the_old_exe_open() {
    let scratch = Scratch::new();
    let exe = scratch.install("portable");
    let install = Install::portable(exe.clone()).unwrap();
    let layout = exe.with_file_name("layout.json");
    fs::write(&layout, b"saved layout").unwrap();
    let payload = image(2);
    let lock = install.lock().unwrap();
    assert!(install.lock().is_err());
    install
        .prepare(download(&payload), &mut payload.as_slice())
        .unwrap();
    assert_eq!(fs::read(&exe).unwrap(), image(1));
    drop(lock);

    let in_use = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&exe)
        .unwrap();
    assert!(install.install_pending().is_err());
    assert_eq!(fs::read(&exe).unwrap(), image(1));
    assert!(install.pending().is_some());
    drop(in_use);

    install.install_pending().unwrap();
    assert_eq!(fs::read(&exe).unwrap(), payload);
    assert_eq!(fs::read(layout).unwrap(), b"saved layout");
    assert!(install.pending().is_none());
}

#[test]
fn corrupt_downloads_and_changed_installations_are_never_installed() {
    let scratch = Scratch::new();
    let exe = scratch.install("portable");
    let install = Install::portable(exe.clone()).unwrap();
    let lock = install.lock().unwrap();
    let payload = image(2);
    assert!(
        install
            .prepare(download(&payload), &mut image(3).as_slice())
            .is_err()
    );
    assert!(install.pending().is_none());
    remove(&install.stage.join(NEXT)).unwrap();

    install
        .prepare(download(&payload), &mut payload.as_slice())
        .unwrap();
    fs::write(&exe, image(4)).unwrap();
    drop(lock);
    assert!(install.install_pending().is_err());
    assert_eq!(fs::read(&exe).unwrap(), image(4));
    assert!(install.pending().is_none());
}

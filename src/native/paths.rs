use super::system::wide;
use rustyfences::layout::{Layout, ZoneContent};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo, GetDriveTypeW,
    GetFileInformationByHandleEx, GetLongPathNameW, OPEN_EXISTING,
};
use windows::core::PCWSTR;

#[derive(Eq, Hash, PartialEq)]
pub(super) enum ReferenceKey {
    File(u64, [u8; 16]),
    Path(PathBuf),
}

pub(super) fn usable(path: &Path) -> bool {
    path.is_absolute()
        && !matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::DeviceNS(_)))
        && path.as_os_str().encode_wide().all(|unit| unit != 0)
}

pub(super) fn shortcut_extension(path: &Path) -> Option<&OsStr> {
    path.extension()
        .filter(|ext| ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url"))
}

pub(super) fn item_display_name(path: &Path, directory: bool) -> &OsStr {
    let name = path.file_name().unwrap_or(path.as_os_str());
    if !directory && shortcut_extension(path).is_some() {
        path.file_stem().unwrap_or(name)
    } else {
        name
    }
}

/// Cheap comparison for directory events and saved paths that have already had their
/// short names expanded. This key is never used as a path for a file operation.
pub(super) fn comparison(path: &Path) -> PathBuf {
    let encoded = path.to_string_lossy().replace('/', r"\").to_lowercase();
    if let Some(unc) = encoded.strip_prefix(r"\\?\unc\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    PathBuf::from(encoded.strip_prefix(r"\\?\").unwrap_or(&encoded))
}

pub(super) fn local_disk(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let drive = match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
        _ => return false,
    };
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: The drive root is a terminated local buffer. Remote drives are excluded
    // so comparing references does not block the window thread on a remote filesystem.
    unsafe { matches!(GetDriveTypeW(PCWSTR(root.as_ptr())), 2 | 3 | 6) }
}

/// Expand DOS aliases without resolving the final symbolic link or junction.
pub(super) fn long_path(path: &Path) -> PathBuf {
    let has_alias = path
        .components()
        .any(|component| component.as_os_str().as_encoded_bytes().contains(&b'~'));
    if !has_alias || !usable(path) || !local_disk(path) {
        return path.to_owned();
    }
    let input = wide(path);
    // SAFETY: The input is a terminated absolute path. None requests the required capacity.
    let capacity = unsafe { GetLongPathNameW(PCWSTR(input.as_ptr()), None) };
    if capacity == 0 || capacity > 32_768 {
        return path.to_owned();
    }
    let mut buffer = vec![0; capacity as usize];
    // SAFETY: The output slice has the capacity requested by Win32. Re-check the returned size
    // in case a rename changed what the system can resolve between the calls.
    let length = unsafe { GetLongPathNameW(PCWSTR(input.as_ptr()), Some(&mut buffer)) };
    if length == 0 || length >= capacity {
        return path.to_owned();
    }
    PathBuf::from(OsString::from_wide(&buffer[..length as usize]))
}

pub(super) fn key(path: &Path) -> ReferenceKey {
    if usable(path)
        && local_disk(path)
        && let Some(info) = file_id(path)
    {
        return ReferenceKey::File(info.VolumeSerialNumber, info.FileId.Identifier);
    }
    // Preserve the spelling of unresolved names so an inaccessible entry on a
    // case-sensitive volume cannot cause another reference to disappear.
    ReferenceKey::Path(path.to_owned())
}

fn file_id(path: &Path) -> Option<FILE_ID_INFO> {
    struct FileHandle(HANDLE);
    impl Drop for FileHandle {
        fn drop(&mut self) {
            // SAFETY: This handle is owned, valid and closed exactly once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let name = wide(path);
    // SAFETY: Open only an existing filesystem object and allow sharing with all operations.
    // OPEN_REPARSE_POINT identifies the link itself when the final entry is a reparse point.
    let handle = FileHandle(unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
        .ok()?
    });
    let mut info = FILE_ID_INFO::default();
    // SAFETY: The file handle is live and the buffer matches the selected information class.
    unsafe {
        GetFileInformationByHandleEx(
            handle.0,
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            size_of_val(&info) as u32,
        )
        .ok()?;
    }
    (info.FileId.Identifier != [0; 16]).then_some(info)
}

pub(super) fn extend_references(items: &mut Vec<PathBuf>, incoming: Vec<PathBuf>) {
    let mut known: HashSet<_> = items.iter().map(|path| key(path)).collect();
    for path in incoming.into_iter().filter(|path| usable(path)) {
        let path = long_path(&path);
        if known.insert(key(&path)) {
            items.push(path);
        }
    }
}

pub(super) fn normalize_layout(layout: &mut Layout) {
    for zone in &mut layout.zones {
        match &mut zone.content {
            ZoneContent::Group { items } => {
                let mut known = HashSet::new();
                for path in items.iter_mut() {
                    *path = long_path(path);
                }
                items.retain(|path| known.insert(key(path)));
            }
            ZoneContent::Folder { path } => *path = long_path(path),
            ZoneContent::Smart { search } => search.root = long_path(&search.root),
            _ => {}
        }
        if let Some(icon) = &mut zone.title_icon {
            *icon = long_path(icon);
        }
    }
    for rule in &mut layout.rules {
        rule.source = long_path(&rule.source);
    }
    let mut known = HashSet::new();
    for path in &mut layout.rule_exclusions {
        *path = long_path(path);
    }
    layout
        .rule_exclusions
        .retain(|path| known.insert(key(path)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_labels_hide_only_file_shortcut_extensions() {
        for (name, directory, label) in [
            ("Game Launcher.LNK", false, "Game Launcher"),
            ("Web.example.url", false, "Web.example"),
            ("Project.lnk", true, "Project.lnk"),
            ("Manual.pdf", false, "Manual.pdf"),
            (".url", false, ".url"),
        ] {
            assert_eq!(item_display_name(Path::new(name), directory), label);
        }
    }
}

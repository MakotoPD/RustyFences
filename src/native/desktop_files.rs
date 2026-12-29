//! Owns the Hidden bit that RustyFences adds to files on the personal desktop.

use super::{paths, system};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::{SHCNE_ATTRIBUTES, SHCNF_PATHW, SHChangeNotify};

const HIDDEN: u32 = FILE_ATTRIBUTE_HIDDEN.0;
const NORMAL: u32 = FILE_ATTRIBUTE_NORMAL.0;
const SPECIAL: u32 = FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_REPARSE_POINT.0;
const ACCESS: u32 = FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0;
// Keep an entry from being renamed or replaced while its identity is checked and written.
const SHARING: FILE_SHARE_MODE = FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Identity {
    volume: u64,
    file: [u8; 16],
    created: u64,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    identity: Identity,
    path: PathBuf,
}

struct Candidate {
    file: File,
    record: Record,
    references: Vec<PathBuf>,
}

fn handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}

fn open_entry(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(ACCESS)
        .share_mode(SHARING.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
}

fn file_info(file: &File) -> windows::core::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: The handle is borrowed from a live file and info is the writable Win32 structure.
    unsafe { GetFileInformationByHandle(handle(file), &mut info) }?;
    Ok(info)
}

fn identity(file: &File, info: &BY_HANDLE_FILE_INFORMATION) -> windows::core::Result<Identity> {
    let mut id = FILE_ID_INFO::default();
    // SAFETY: id is a writable buffer of the size and type required by FileIdInfo.
    unsafe {
        GetFileInformationByHandleEx(
            handle(file),
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            size_of_val(&id) as u32,
        )
    }?;
    let created = info.ftCreationTime;
    Ok(Identity {
        volume: id.VolumeSerialNumber,
        file: id.FileId.Identifier,
        created: (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
    })
}

fn final_path(file: &File) -> io::Result<PathBuf> {
    let flags = GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0);
    // SAFETY: The handle is live and an empty buffer requests the required capacity.
    let needed = unsafe { GetFinalPathNameByHandleW(handle(file), &mut [], flags) } as usize;
    if needed == 0 || needed > 32_768 {
        return Err(io::Error::last_os_error());
    }
    let mut name = vec![0; needed];
    // SAFETY: name is a writable buffer of the requested capacity.
    let length = unsafe { GetFinalPathNameByHandleW(handle(file), &mut name, flags) } as usize;
    if length == 0 || length >= name.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(OsString::from_wide(&name[..length]).into())
}

fn set_hidden(file: &File, path: &Path, hidden: bool) -> windows::core::Result<()> {
    let attributes = file_info(file)?.dwFileAttributes;
    if (attributes & HIDDEN != 0) == hidden {
        return Ok(());
    }
    let attributes = if hidden {
        (attributes & !NORMAL) | HIDDEN
    } else {
        attributes & !HIDDEN
    };
    let info = FILE_BASIC_INFO {
        // Zero timestamps ask Windows to preserve the existing values.
        FileAttributes: if attributes == 0 { NORMAL } else { attributes },
        ..Default::default()
    };
    let name = system::wide(path);
    // SAFETY: file is live and info is a correctly sized FILE_BASIC_INFO. The shell
    // notification uses a path that stays null-terminated for the duration of the call.
    unsafe {
        SetFileInformationByHandle(
            handle(file),
            FileBasicInfo,
            (&info as *const FILE_BASIC_INFO).cast(),
            size_of_val(&info) as u32,
        )?;
        SHChangeNotify(
            SHCNE_ATTRIBUTES,
            SHCNF_PATHW,
            Some(name.as_ptr().cast()),
            None,
        );
    }
    Ok(())
}

fn restore(record: &Record) -> Result<(), String> {
    if let Ok(file) = open_entry(&record.path) {
        let info = file_info(&file).map_err(|error| error.to_string())?;
        if identity(&file, &info).map_err(|error| error.to_string())? == record.identity {
            return restore_open(&file, &info, &record.path);
        }
    }

    // Locate the original object after a rename or a move on the same volume.
    let volume_hint = record.path.parent().ok_or("Missing desktop path.")?;
    let directory = OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(volume_hint)
        .map_err(|error| error.to_string())?;
    let volume_info = file_info(&directory).map_err(|error| error.to_string())?;
    let volume_id = identity(&directory, &volume_info).map_err(|error| error.to_string())?;
    if volume_id.volume != record.identity.volume {
        return Err("The volume of the original desktop file is unavailable.".into());
    }
    let descriptor = FILE_ID_DESCRIPTOR {
        dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: ExtendedFileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            ExtendedFileId: FILE_ID_128 {
                Identifier: record.identity.file,
            },
        },
    };
    // SAFETY: The directory is a live volume hint and the descriptor contains an initialized
    // extended file ID. The successful open transfers ownership of a new handle.
    let result = unsafe {
        OpenFileById(
            handle(&directory),
            &descriptor,
            ACCESS,
            SHARING,
            None,
            FILE_FLAG_OPEN_REPARSE_POINT,
        )
    };
    let object = match result {
        Ok(object) => object,
        Err(error)
            if error.code() == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.to_hresult() =>
        {
            return Ok(());
        }
        Err(error) => return Err(error.to_string()),
    };
    // SAFETY: OpenFileById returned a new owned handle and File will close it once.
    let file = unsafe { File::from_raw_handle(object.0) };
    let info = file_info(&file).map_err(|error| error.to_string())?;
    if identity(&file, &info).map_err(|error| error.to_string())? != record.identity {
        return Ok(());
    }
    let path = final_path(&file).map_err(|error| error.to_string())?;
    restore_open(&file, &info, &path)
}

fn restore_open(file: &File, info: &BY_HANDLE_FILE_INFORMATION, path: &Path) -> Result<(), String> {
    if info.dwFileAttributes & SPECIAL != 0 {
        return Err("The previously hidden item is now a special file.".into());
    }
    set_hidden(file, path, false).map_err(|error| error.to_string())
}

struct Session {
    root: PathBuf,
    root_key: PathBuf,
    journal: PathBuf,
    records: BTreeMap<Identity, Record>,
    _lock: File,
}

impl Session {
    fn open(journal: &Path, root: PathBuf) -> Result<Self, String> {
        let root_key = paths::comparison(&root);
        let root = root.canonicalize().map_err(|error| error.to_string())?;
        if !paths::local_disk(&root) {
            return Err("Desktop file visibility needs a local desktop folder.".into());
        }
        let directory = journal
            .parent()
            .ok_or("Desktop recovery needs a settings directory.")?;
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(journal.with_extension("lock"))
            .map_err(|error| error.to_string())?;
        if file_info(&lock)
            .map_err(|error| error.to_string())?
            .dwFileAttributes
            & SPECIAL
            != 0
        {
            return Err("The desktop visibility lock must be an ordinary file.".into());
        }
        let records = match OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(journal)
        {
            Ok(file) => {
                if file_info(&file)
                    .map_err(|error| error.to_string())?
                    .dwFileAttributes
                    & SPECIAL
                    != 0
                {
                    return Err("The desktop recovery journal must be an ordinary file.".into());
                }
                let records: Vec<Record> = serde_json::from_reader(file)
                    .map_err(|error| format!("{}: {error}", journal.display()))?;
                records
                    .into_iter()
                    .map(|record| (record.identity, record))
                    .collect()
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error.to_string()),
        };
        Ok(Self {
            root,
            root_key,
            journal: journal.into(),
            records,
            _lock: lock,
        })
    }

    fn candidate(&self, path: &Path) -> Option<(File, Record)> {
        let parent = paths::comparison(path.parent()?);
        if !paths::usable(path)
            || (parent != self.root_key && parent != paths::comparison(&self.root))
        {
            return None;
        }
        let file = open_entry(path).ok()?;
        let info = file_info(&file).ok()?;
        if info.dwFileAttributes & SPECIAL != 0 || info.nNumberOfLinks != 1 {
            return None;
        }
        let identity = identity(&file, &info).ok()?;
        if identity.file == [0; 16]
            || (info.dwFileAttributes & HIDDEN != 0 && !self.records.contains_key(&identity))
        {
            return None;
        }
        let path = final_path(&file).ok()?;
        (path.parent()? == self.root).then_some((file, Record { identity, path }))
    }

    fn sync(&mut self, paths: &[PathBuf], exposed: &mut HashSet<PathBuf>) -> Result<(), String> {
        exposed.clear();
        let mut candidates: BTreeMap<_, Candidate> = BTreeMap::new();
        for path in paths {
            if let Some((file, record)) = self.candidate(path) {
                candidates
                    .entry(record.identity)
                    .or_insert_with(|| Candidate {
                        file,
                        record,
                        references: Vec::new(),
                    })
                    .references
                    .push(path.clone());
            }
        }
        // Existing records still belong to us if updating the journal for a new file fails.
        exposed.extend(
            candidates
                .values()
                .filter(|candidate| self.records.contains_key(&candidate.record.identity))
                .flat_map(|candidate| candidate.references.iter().cloned()),
        );

        let mut first_error = None;
        let mut next = BTreeMap::new();
        for (&identity, record) in &self.records {
            if !candidates.contains_key(&identity)
                && let Err(error) = restore(record)
            {
                first_error.get_or_insert_with(|| format!("{}: {error}", record.path.display()));
                next.insert(identity, record.clone());
            }
        }
        for (&identity, candidate) in &candidates {
            next.insert(identity, candidate.record.clone());
        }
        if next != self.records {
            // Write the recovery records before changing any new file. Keeping a record after
            // a crash between these two operations is safe: restoring a visible file is a no-op.
            if next.is_empty() {
                fs::remove_file(&self.journal)
                    .or_else(|error| {
                        if error.kind() == io::ErrorKind::NotFound {
                            Ok(())
                        } else {
                            Err(error)
                        }
                    })
                    .map_err(|error| error.to_string())?;
            } else {
                system::save_json(&self.journal, &next.values().collect::<Vec<_>>())?;
            }
            self.records = next;
        }

        for candidate in candidates.into_values() {
            match set_hidden(&candidate.file, &candidate.record.path, true) {
                Ok(()) => exposed.extend(candidate.references),
                Err(error) => {
                    first_error.get_or_insert_with(|| {
                        format!("{}: {error}", candidate.record.path.display())
                    });
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

#[derive(Default)]
pub(super) struct DesktopFiles {
    journal: Option<PathBuf>,
    session: Option<Session>,
    exposed: HashSet<PathBuf>,
    previous: Option<(bool, Vec<PathBuf>)>,
    #[cfg(test)]
    test_root: Option<PathBuf>,
}

impl DesktopFiles {
    pub fn for_profile(layout: &Path) -> Self {
        // Real installations share a per-user journal and lock. An isolated desktop uses
        // its own profile, so testing does not touch the live desktop's recovery data.
        let directory = if std::env::var_os("RUSTYFILES_DESKTOP_DIR").is_some() {
            layout.parent().map(Path::to_owned)
        } else {
            std::env::var_os("LOCALAPPDATA")
                .filter(|value| !value.is_empty())
                .map(|path| PathBuf::from(path).join("rustyfences"))
                .or_else(|| layout.parent().map(Path::to_owned))
        };
        let mut files = Self::default();
        files.journal = directory.map(|dir| dir.join("desktop-file-visibility.json"));
        files
    }

    #[cfg(test)]
    pub fn for_test(root: PathBuf, journal: PathBuf) -> Self {
        let mut files = Self::default();
        files.journal = Some(journal);
        files.test_root = Some(root);
        files
    }

    pub fn exposes(&self, path: &Path) -> bool {
        self.exposed.contains(path)
    }

    pub fn invalidate(&mut self) {
        self.previous = None;
    }

    pub fn update(&mut self, active: bool, mut paths: Vec<PathBuf>) -> Result<(), String> {
        let Some(journal) = &self.journal else {
            return Ok(());
        };
        if !active {
            paths.clear();
        }
        paths.sort_unstable();
        paths.dedup();
        if self
            .previous
            .as_ref()
            .is_some_and(|(enabled, previous)| *enabled == active && *previous == paths)
        {
            return Ok(());
        }
        self.previous = None;
        if self.session.is_none() {
            if !active && !journal.is_file() {
                return Ok(());
            }
            #[cfg(test)]
            let root = self
                .test_root
                .clone()
                .map_or_else(system::desktop_folder, Ok)?;
            #[cfg(not(test))]
            let root = system::desktop_folder()?;
            self.session = Some(Session::open(journal, root)?);
        }
        let session = self
            .session
            .as_mut()
            .expect("open desktop visibility journal");
        session.sync(&paths, &mut self.exposed)?;
        if !active {
            self.session = None;
        }
        self.previous = Some((active, paths));
        Ok(())
    }

    pub fn restore(&mut self) -> Result<(), String> {
        self.invalidate();
        self.update(false, Vec::new())
    }
}

impl Drop for DesktopFiles {
    fn drop(&mut self) {
        if let Some(session) = &mut self.session
            && let Err(error) = session.sync(&[], &mut self.exposed)
        {
            eprintln!("RustyFences desktop file recovery: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::MetadataExt;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "RustyFences-desktop-files-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&path).unwrap();
            fs::create_dir(path.join("Desktop")).unwrap();
            Self(path)
        }

        fn desktop(&self) -> PathBuf {
            self.0.join("Desktop")
        }

        fn visibility(&self) -> DesktopFiles {
            DesktopFiles::for_test(self.desktop(), self.0.join("visibility.json"))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn attributes(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().file_attributes()
    }

    #[test]
    fn changes_only_visible_regular_files_directly_on_the_personal_desktop() {
        let scratch = Scratch::new();
        let desktop = scratch.desktop();
        let target = desktop.join("Group.txt");
        let already_hidden = desktop.join("Private.txt");
        let outside = scratch.0.join("Other.txt");
        let folder = desktop.join("Folder");
        let hard_link = desktop.join("Alias.txt");
        fs::create_dir(&folder).unwrap();
        let nested = folder.join("Nested.txt");
        for path in [&target, &already_hidden, &outside, &nested] {
            fs::write(path, b"fixture").unwrap();
        }
        fs::hard_link(&outside, &hard_link).unwrap();
        set_hidden(&open_entry(&already_hidden).unwrap(), &already_hidden, true).unwrap();
        let before = attributes(&target);

        let mut files = scratch.visibility();
        files
            .update(
                true,
                vec![
                    target.clone(),
                    already_hidden.clone(),
                    outside.clone(),
                    folder.clone(),
                    nested.clone(),
                    hard_link.clone(),
                ],
            )
            .unwrap();
        assert_eq!(attributes(&target), (before & !NORMAL) | HIDDEN);
        assert!(files.exposes(&target));
        assert!(!files.exposes(&already_hidden));
        assert_ne!(attributes(&already_hidden) & HIDDEN, 0);
        for path in [&outside, &folder, &nested, &hard_link] {
            assert_eq!(attributes(path) & HIDDEN, 0);
        }
        assert_eq!(fs::read(&target).unwrap(), b"fixture");
        assert!(scratch.0.join("visibility.json").is_file());
        assert!(
            scratch
                .visibility()
                .update(true, vec![target.clone()])
                .is_err()
        );
        files.update(true, Vec::new()).unwrap();
        assert!(!files.exposes(&target));
        assert_eq!(attributes(&target), before);
        assert_ne!(attributes(&already_hidden) & HIDDEN, 0);
        assert!(!scratch.0.join("visibility.json").exists());
    }

    #[test]
    fn recovery_restores_a_moved_file_without_touching_a_replacement() {
        let scratch = Scratch::new();
        let source = scratch.desktop().join("Original.txt");
        let moved = scratch.0.join("Moved.txt");
        fs::write(&source, b"original").unwrap();
        let mut files = scratch.visibility();
        files.update(true, vec![source.clone()]).unwrap();
        // A killed process loses its lock without getting to run DesktopFiles::drop.
        drop(files.session.take());
        fs::rename(&source, &moved).unwrap();
        fs::write(&source, b"replacement").unwrap();
        set_hidden(&open_entry(&source).unwrap(), &source, true).unwrap();

        scratch.visibility().restore().unwrap();
        assert_eq!(attributes(&moved) & HIDDEN, 0);
        assert_ne!(attributes(&source) & HIDDEN, 0);
        assert!(!scratch.0.join("visibility.json").exists());
    }
}

use super::{App, Ole, paths, system};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Shell::{
    BHID_Transfer, FOF_NO_CONNECTED_ELEMENTS, FOF_RENAMEONCOLLISION, FOFX_ADDUNDORECORD,
    FOFX_PRESERVEFILEEXTENSIONS, FOLDERID_RecycleBinFolder, FileOperation, IFileOperation, ILFree,
    IShellItem, ITransferSource, SHCreateItemFromIDList, SHCreateItemFromParsingName,
    SHGetKnownFolderIDList, TSF_NORMAL,
};
use windows::core::PCWSTR;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Operation {
    Copy,
    Move,
    Recycle,
}

impl Operation {
    fn verb(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Move => "move",
            Self::Recycle => "recycle",
        }
    }
}

pub(super) struct Outcome {
    pub folder: PathBuf,
    pub result: Result<(), String>,
}

impl App {
    pub(super) fn portal_operation(
        &mut self,
        id: &str,
        folder: PathBuf,
        items: Vec<PathBuf>,
        operation: Operation,
    ) -> Result<(), String> {
        let Some(zone) = self.layout.zone(id) else {
            return Ok(());
        };
        let enabled = match operation {
            Operation::Copy => zone.style.portal_copy_drop,
            Operation::Move => zone.style.portal_copy_drop && zone.style.portal_move_drop,
            Operation::Recycle => zone.style.portal_recycle,
        };
        if !enabled
            || self.source(zone) != Some(rustyfences::organize::Source::Folder(folder.clone()))
        {
            return Ok(());
        }
        let mut unique = HashSet::new();
        let items: Vec<_> = items
            .into_iter()
            .filter(|item| {
                paths::usable(item)
                    && (operation != Operation::Recycle || item.parent() == Some(folder.as_path()))
                    && unique.insert(item.clone())
            })
            .collect();
        if items.is_empty() {
            return Ok(());
        }
        if self.portal_busy.swap(true, Ordering::AcqRel) {
            return Err("A folder file operation is already running.".into());
        }
        struct Busy(Arc<AtomicBool>);
        impl Drop for Busy {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let busy = Busy(Arc::clone(&self.portal_busy));
        let tx = self.portal_tx.clone();
        std::thread::Builder::new()
            .name("RustyFences portal file operation".into())
            .spawn(move || {
                // SAFETY: This worker owns a fresh STA for the lifetime of the Shell operation.
                let result = match unsafe { OleInitialize(None) } {
                    Ok(()) => {
                        let _ole = Ole;
                        match operation {
                            Operation::Copy | Operation::Move => {
                                transfer(&items, &folder, operation)
                            }
                            Operation::Recycle => recycle(&items),
                        }
                    }
                    Err(error) => Err(format!(
                        "Could not initialize the Windows file operation. {error}"
                    )),
                };
                drop(busy);
                let _ = tx.send(Outcome { folder, result });
            })
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

fn shell_item(path: &Path) -> windows::core::Result<IShellItem> {
    let name = system::wide(path);
    // SAFETY: The caller initialized COM. The terminated path outlives the call.
    unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }
}

pub(super) fn transfer(
    items: &[PathBuf],
    folder: &Path,
    operation: Operation,
) -> Result<(), String> {
    let physical_folder = folder
        .canonicalize()
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut sources = Vec::new();
    for path in items {
        let metadata = path
            .symlink_metadata()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if metadata.is_dir()
            && metadata.file_attributes() & REPARSE_POINT == 0
            && let Ok(source) = path.canonicalize()
            && physical_folder.starts_with(source)
        {
            return Err(format!(
                "A folder cannot be transferred into itself. {}",
                path.display()
            ));
        }
        if operation == Operation::Move
            && path
                .parent()
                .and_then(|parent| parent.canonicalize().ok())
                .as_ref()
                == Some(&physical_folder)
        {
            continue;
        }
        sources.push(path);
    }
    if sources.is_empty() {
        return Ok(());
    }
    let run = || -> windows::core::Result<bool> {
        let destination = shell_item(folder)?;
        // SAFETY: All Shell interfaces stay in this STA. Each Shell item remains live through
        // the call which queues it, and null asks Windows to keep its original name.
        unsafe {
            let native: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            native.SetOperationFlags(
                FOF_RENAMEONCOLLISION
                    | FOF_NO_CONNECTED_ELEMENTS
                    | FOFX_ADDUNDORECORD
                    | FOFX_PRESERVEFILEEXTENSIONS,
            )?;
            for path in sources {
                let source = shell_item(path)?;
                match operation {
                    Operation::Copy => {
                        native.CopyItem(&source, &destination, PCWSTR::null(), None)?
                    }
                    Operation::Move => {
                        native.MoveItem(&source, &destination, PCWSTR::null(), None)?
                    }
                    Operation::Recycle => {
                        unreachable!("recycling does not use a transfer destination")
                    }
                }
            }
            native.PerformOperations()?;
            Ok(!native.GetAnyOperationsAborted()?.as_bool())
        }
    };
    match run() {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!(
            "Windows did not finish the {} operation. Some items may already have changed.",
            operation.verb()
        )),
        Err(error) => Err(format!(
            "Could not {} items into {}. {error}",
            operation.verb(),
            folder.display()
        )),
    }
}

fn recycle(items: &[PathBuf]) -> Result<(), String> {
    // SAFETY: This STA gets an allocated absolute PIDL for the virtual Recycle Bin.
    let pidl = unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) }
        .map_err(|error| format!("The Recycle Bin is unavailable. {error}"))?;
    // SAFETY: The Shell copies the live PIDL into its item. The original is freed exactly once.
    let destination: windows::core::Result<IShellItem> = unsafe {
        let item = SHCreateItemFromIDList(pidl);
        ILFree(Some(pidl));
        item
    };
    let destination =
        destination.map_err(|error| format!("The Recycle Bin is unavailable. {error}"))?;
    let item_error = |path: &Path, error| format!("Could not recycle {}. {error}", path.display());
    for path in items {
        let item = shell_item(path).map_err(|error| item_error(path, error))?;
        // SAFETY: The source item and its parent live in this STA. RecycleItem is a distinct
        // Shell verb. It never uses the separate RemoveItem method for permanent deletion.
        unsafe {
            let parent = item.GetParent().map_err(|error| item_error(path, error))?;
            let source: ITransferSource = parent
                .BindToHandler(None, &BHID_Transfer)
                .map_err(|error| item_error(path, error))?;
            source
                .RecycleItem(&item, &destination, TSF_NORMAL.0 as u32)
                .map_err(|error| item_error(path, error))?;
        }
    }
    Ok(())
}

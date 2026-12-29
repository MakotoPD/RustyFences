use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn executable() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("RUSTYFILES_EXE")?);
    path.is_absolute().then_some(path).filter(|path| {
        path.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("rustyfiles.exe"))
    })
}

pub(super) fn search() -> Result<(), String> {
    let Some(executable) = executable() else {
        return Ok(());
    };
    Command::new(executable)
        .arg("--quick-search")
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open RustyFiles HyperSearch. {error}"))
}

pub(super) fn preview(path: &Path) -> bool {
    let (Some(executable), Some(path)) = (executable(), path.to_str()) else {
        return false;
    };
    if path
        .chars()
        .any(|character| character.is_control() || character == '|')
    {
        return false;
    }
    // RustyFiles hands this argument to its running DirectLook, or starts it when needed.
    // An ordinary --look argument opens a preview even if the current one is already open.
    Command::new(executable)
        .args(["--directlook", "--msg", &format!("\u{1}dl:toggle|{path}")])
        .spawn()
        .is_ok()
}

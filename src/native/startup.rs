use super::{paths, system};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::UI::Shell::{FOLDERID_Startup, IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR, w};

const DISPATCH: &str = "--startup-dispatch";
const EXECUTABLE: &str = "rustyfences.exe";
const HELPER: &str = "RustyFencesStartup.exe";
const RECIPE: &str = "launch.json";

#[derive(Serialize, Deserialize)]
struct Startup {
    profile: PathBuf,
    executable: PathBuf,
    catalog: Option<PathBuf>,
    look: Option<PathBuf>,
    host: Option<PathBuf>,
    host_profile: Option<PathBuf>,
}

#[derive(Deserialize)]
struct Installed {
    version: String,
    exe: String,
}

fn shortcut(layout: &Path) -> Result<PathBuf, String> {
    let folder = if std::env::var_os("RUSTYFENCES_CONFIG_DIR").is_some()
        && let Some(scratch) = std::env::var_os("RUSTYFENCES_STARTUP_DIR")
    {
        let scratch = PathBuf::from(scratch);
        if !scratch.is_absolute() || !scratch.is_dir() {
            return Err("The test Startup folder is unavailable.".into());
        }
        scratch
    } else {
        system::known_folder(&FOLDERID_Startup)?
    };
    // The shortcut must have the same name after updating the executable.
    let profile = paths::comparison(layout);
    let digest = Sha256::digest(profile.to_string_lossy().as_bytes());
    let id = u128::from_be_bytes(digest[..16].try_into().expect("16-byte digest prefix"));
    Ok(folder.join(format!("RustyFences-{id:032x}.lnk")))
}

fn data(layout: &Path) -> PathBuf {
    layout.with_file_name("startup")
}

pub(super) fn enabled(layout: &Path) -> bool {
    data(layout).join(RECIPE).is_file() && shortcut(layout).is_ok_and(|shortcut| shortcut.is_file())
}

pub(super) fn toggle(layout: &Path) -> Result<(), String> {
    if enabled(layout) {
        return unregister(layout);
    }
    let shortcut = shortcut(layout)?;
    if shortcut.exists() {
        return Err(format!(
            "A shortcut already exists at {}.",
            shortcut.display()
        ));
    }
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let catalog = executable
        .parent()
        .and_then(Path::parent)
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("rustyfences"))
                && installed_executable(path).is_some()
        })
        .map(Path::to_owned);
    let look = std::env::var_os("RUSTYFILES_LOOK")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            catalog
                .as_deref()?
                .parent()
                .map(|root| root.join("look.json"))
        });
    let recipe = Startup {
        profile: layout
            .parent()
            .ok_or("Missing RustyFences profile directory.")?
            .to_owned(),
        executable,
        catalog,
        look,
        host: std::env::var_os("RUSTYFILES_EXE")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute()),
        host_profile: std::env::var_os("RUSTYFILES_CONFIG_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute()),
    };
    let directory = data(layout);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let helper = directory.join(HELPER);
    let result = (|| {
        system::save_json(&directory.join(RECIPE), &recipe)?;
        // Keep the entry valid when the host rotates the installed version directory.
        fs::copy(&recipe.executable, &helper).map_err(|error| error.to_string())?;
        write_shortcut(&shortcut, &helper)
    })();
    if result.is_err() {
        let _ = unregister(layout);
    }
    result
}

fn shell_path(path: &Path) -> Vec<u16> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let prefix = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    if let Some(unc) = wide.strip_prefix(prefix(r"\\?\UNC\").as_slice()) {
        return prefix(r"\\")
            .into_iter()
            .chain(unc.iter().copied())
            .chain([0])
            .collect();
    }
    wide.strip_prefix(prefix(r"\\?\").as_slice())
        .unwrap_or(&wide)
        .iter()
        .copied()
        .chain([0])
        .collect()
}

fn write_shortcut(path: &Path, helper: &Path) -> Result<(), String> {
    // Shell Link does not accept a verbatim Win32 path even though the
    // filesystem uses that spelling for the canonical profile directory.
    let path = shell_path(path);
    let helper = shell_path(helper);
    let arguments = system::wide(DISPATCH);
    // SAFETY: The tray controller has initialized OLE. All paths and arguments
    // are terminated and live while the Shell Link object copies them.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("Could not create the Startup shortcut: {error}"))?;
        (|| -> windows::core::Result<()> {
            link.SetPath(PCWSTR(helper.as_ptr()))?;
            link.SetArguments(PCWSTR(arguments.as_ptr()))?;
            link.SetDescription(w!("Start RustyFences at sign-in"))?;
            link.cast::<IPersistFile>()?
                .Save(PCWSTR(path.as_ptr()), true)
        })()
        .map_err(|error| format!("Could not save the Startup shortcut: {error}"))
    }
}

pub(super) fn unregister(layout: &Path) -> Result<(), String> {
    let directory = data(layout);
    if !directory.join(RECIPE).is_file() {
        return Ok(());
    }
    for path in [
        shortcut(layout)?,
        directory.join(HELPER),
        directory.join(RECIPE),
    ] {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    let _ = fs::remove_dir(directory);
    Ok(())
}

fn installed_executable(directory: &Path) -> Option<PathBuf> {
    let installed: Installed =
        serde_json::from_slice(&fs::read(directory.join("installed.json")).ok()?).ok()?;
    if !installed.exe.eq_ignore_ascii_case(EXECUTABLE)
        || installed.version.is_empty()
        || !installed
            .version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let exe = directory.join(installed.version).join(installed.exe);
    exe.is_file().then_some(exe)
}

pub(super) fn dispatch() -> Result<(), String> {
    let current = std::env::current_exe().map_err(|error| error.to_string())?;
    if current.file_name() != Some(std::ffi::OsStr::new(HELPER)) {
        return Ok(());
    }
    let recipe: Startup = serde_json::from_slice(
        &fs::read(current.with_file_name(RECIPE)).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let executable = if let Some(catalog) = recipe.catalog {
        let Some(executable) = installed_executable(&catalog) else {
            return Ok(());
        };
        executable
    } else {
        recipe.executable
    };
    if executable == current
        || !executable.is_absolute()
        || !executable.is_file()
        || !recipe.profile.is_absolute()
    {
        return Ok(());
    }
    let mut command = Command::new(&executable);
    command
        .arg("--background")
        .env("RUSTYFENCES_CONFIG_DIR", recipe.profile);
    if let Some(look) = recipe.look {
        command.env("RUSTYFILES_LOOK", look);
    }
    if let Some(host) = recipe.host {
        command.env("RUSTYFILES_EXE", host);
    }
    if let Some(profile) = recipe.host_profile {
        command.env("RUSTYFILES_CONFIG_DIR", profile);
    }
    if let Some(directory) = executable.parent() {
        command.current_dir(directory);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(super) fn is_dispatch(args: &[std::ffi::OsString]) -> bool {
    matches!(args, [only] if only == DISPATCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_link_paths_keep_the_original_spelling_without_verbatim_prefixes() {
        for (path, expected) in [
            (r"\\?\C:\Pulpit\Żółty.lnk", r"C:\Pulpit\Żółty.lnk"),
            (
                r"\\?\UNC\server\share\Żółty.lnk",
                r"\\server\share\Żółty.lnk",
            ),
            (r"C:\Pulpit\Żółty.lnk", r"C:\Pulpit\Żółty.lnk"),
        ] {
            assert_eq!(shell_path(Path::new(path)), system::wide(expected));
        }
    }

    #[test]
    fn catalog_startup_follows_the_installed_version_and_rejects_traversal() {
        let dir = std::env::temp_dir().join(format!(
            "RustyFences-startup-catalog-{}",
            std::process::id()
        ));
        for version in ["1.0.0", "1.1.0"] {
            let folder = dir.join(version);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(EXECUTABLE), []).unwrap();
            fs::write(
                dir.join("installed.json"),
                format!(r#"{{"version":"{version}","exe":"rustyfences.exe"}}"#),
            )
            .unwrap();
            assert_eq!(installed_executable(&dir), Some(folder.join(EXECUTABLE)));
        }
        fs::write(
            dir.join("installed.json"),
            br#"{"version":"..\other","exe":"rustyfences.exe"}"#,
        )
        .unwrap();
        assert!(installed_executable(&dir).is_none());
        fs::remove_file(dir.join("installed.json")).unwrap();
        for version in ["1.0.0", "1.1.0"] {
            fs::remove_file(dir.join(version).join(EXECUTABLE)).unwrap();
            fs::remove_dir(dir.join(version)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}

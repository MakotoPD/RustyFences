#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use rustyfences::layout::Layout;
use std::env;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::process::ExitCode;

#[cfg(windows)]
mod native;

const USAGE: &str = "Usage: rustyfences [--create-fence <x> <y> | --draw-fence | --select-fences | --settings | --peek]\n       rustyfences [--show-fences | --hide-fences | --toggle-fences | --undo | --redo | --quit | --uninstall]\n       rustyfences check-config <layout.json>\n       rustyfences config show [layout.json]\n       rustyfences fence list [layout.json]";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        #[cfg(windows)]
        [flag, pid] if flag == "--apply-standalone-update" => {
            return native::apply_update(pid);
        }
        #[cfg(windows)]
        [flag, path, size] if flag == "--pdf-thumbnail" => native::pdf_thumbnail(path, size),
        [flag] if flag == "--help" || flag == "-h" => println!("{USAGE}"),
        [flag] if flag == "--version" || flag == "-V" => {
            println!("rustyfences {}", env!("CARGO_PKG_VERSION"));
        }
        [command, path] if command == "check-config" => {
            if let Err(error) = check_config(Path::new(path)) {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        }
        [command, verb, rest @ ..]
            if (command == "config" && verb == "show")
                || (command == "fence" && verb == "list") =>
        {
            let result = match rest {
                [] => current_config(),
                [path] => read_config(Path::new(path)),
                _ => Err("Supply at most one layout path.".into()),
            };
            let result = result.and_then(|layout| {
                if command == "fence" {
                    serde_json::to_string_pretty(&layout.zones)
                } else {
                    serde_json::to_string_pretty(&layout)
                }
                .map_err(|error| error.to_string())
            });
            match result {
                Ok(output) => println!("{output}"),
                Err(error) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            }
        }
        _ => {
            #[cfg(windows)]
            if let Err(error) = native::run(&args) {
                if args.iter().any(|arg| arg == "--uninstall") {
                    eprintln!("{error}");
                } else {
                    native::report(None, &error);
                }
                return ExitCode::FAILURE;
            }
            #[cfg(not(windows))]
            {
                eprintln!("RustyFences requires Windows.\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    ExitCode::SUCCESS
}

fn check_config(path: &Path) -> Result<(), String> {
    let layout = read_config(path)?;
    println!("Valid layout: {} zone(s).", layout.zones.len());
    Ok(())
}

fn read_config(path: &Path) -> Result<Layout, String> {
    let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let layout: Layout = serde_json::from_reader(BufReader::new(file))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    layout
        .validate()
        .map_err(|error| format!("{}: {error}", path.display()))?;

    Ok(layout)
}

#[cfg(windows)]
fn current_config() -> Result<Layout, String> {
    native::current_config()
}

#[cfg(not(windows))]
fn current_config() -> Result<Layout, String> {
    Err("Supply a layout.json path when running outside Windows.".into())
}

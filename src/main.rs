#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use rustyfences::layout::Layout;
use std::env;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::process::ExitCode;

#[cfg(windows)]
mod native;

const USAGE: &str = "Usage: rustyfences [--create-fence <x> <y> | --draw-fence | --settings | --peek | --toggle-fences | --undo | --redo]\n       rustyfences check-config <layout.json>";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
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
        _ => {
            #[cfg(windows)]
            if let Err(error) = native::run(&args) {
                native::report(None, &error);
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
    let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let layout: Layout = serde_json::from_reader(BufReader::new(file))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    layout
        .validate()
        .map_err(|error| format!("{}: {error}", path.display()))?;

    println!("Valid layout: {} zone(s).", layout.zones.len());
    Ok(())
}

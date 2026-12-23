//! Command-line arguments, for the first launch and for every launch after it
//! (the single-instance plugin forwards those to the running process).
//!
//! `--capture` starts a region capture, `--open <image>` opens a file in the
//! editor and `--shelf` opens the shelf. Nothing here reads the shelf, because
//! any program could ask. Nothing else is recognised here; `permission` answers
//! its own private probe argument before the app starts.

use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::{overlay, shelf_window};

#[derive(Debug, PartialEq)]
enum Request {
    Capture,
    Shelf,
    Open(PathBuf),
}

fn requests(args: impl Iterator<Item = String>, cwd: Option<&Path>) -> Vec<Request> {
    let mut args = args;
    let mut requests = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--capture" => requests.push(Request::Capture),
            "--shelf" => requests.push(Request::Shelf),
            "--open" => {
                if let Some(path) = args.next() {
                    let path = PathBuf::from(path);
                    requests.push(Request::Open(match (path.is_absolute(), cwd) {
                        (false, Some(cwd)) => cwd.join(path),
                        _ => path,
                    }));
                }
            }
            _ => {}
        }
    }
    requests
}

/// Whether the arguments asked for anything.
pub fn handle(
    app: &AppHandle,
    args: impl Iterator<Item = String>,
    cwd: Option<&Path>,
    second_launch: bool,
) -> bool {
    let requests = requests(args, cwd);
    for request in &requests {
        match request {
            Request::Capture => overlay::begin_capture(app.clone()),
            Request::Shelf => shelf_window::show(app),
            Request::Open(path) => overlay::open_file(app, path),
        }
    }
    let acted = !requests.is_empty();
    if second_launch && !acted {
        overlay::begin_capture(app.clone());
    }
    acted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(line: &str) -> Vec<Request> {
        let args = line.split(' ').map(str::to_string);
        requests(args, Some(Path::new("/pictures")))
    }

    /// A shortcut bound on Wayland is also what starts the app when it does
    /// not run, and a plain start stays in the background.
    #[test]
    fn the_command_for_wayland_captures_at_a_first_launch_too() {
        for app_image in ["", "/apps/Axio.AppImage"] {
            let command = crate::start::command(app_image);
            let (_, arguments) = command.split_once(' ').expect("no argument");
            assert_eq!(asked(arguments), [Request::Capture], "{command}");
        }
    }

    #[test]
    fn a_file_is_found_from_the_folder_of_the_second_launch() {
        assert_eq!(
            asked("--open shot.png"),
            [Request::Open("/pictures/shot.png".into())]
        );
        assert_eq!(
            asked("--open /shot.png"),
            [Request::Open("/shot.png".into())]
        );
        assert_eq!(asked("--shelf"), [Request::Shelf]);
        assert_eq!(asked("--open"), []);
        assert_eq!(asked("--unknown"), []);
    }
}

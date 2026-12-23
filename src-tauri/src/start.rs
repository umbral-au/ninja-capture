//! What someone meets when the app starts. It has no window of its own, so
//! anything that does not work has to be said, and nothing here may end it.

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::state::AppState;
use crate::{CAPTURE_SHORTCUT, hotkey, overlay, settings};

/// Register the saved shortcut or else the default, and say what the user has
/// to know when the saved one did not work. Another program may hold both on
/// Windows and X11; macOS lets several apps register the same one.
pub fn shortcut(
    saved: &str,
    mut register: impl FnMut(&str) -> Result<(), String>,
) -> Option<String> {
    let error = register(saved).err()?;
    eprintln!("axio-capture: {error}");
    let reason = if hotkey::parse(saved).is_ok() {
        "Another program is probably using it."
    } else {
        "It is not a valid shortcut."
    };
    let standby = saved != CAPTURE_SHORTCUT && register(CAPTURE_SHORTCUT).is_ok();
    let until_then = if standby {
        format!("press {}", readable(CAPTURE_SHORTCUT))
    } else if cfg!(target_os = "macos") {
        "choose Capture region from the menu bar icon".into()
    } else {
        "choose Capture region from the tray icon, or start Axio Capture again".into()
    };
    Some(format!(
        "Axio Capture could not use its shortcut, {}. {reason}\n\nYou can choose another one in \
         Settings. Until then, {until_then}.",
        readable(saved)
    ))
}

/// The shortcut to press now: the saved one, the default that stands in for
/// it, or none.
pub fn working_shortcut(app: &AppHandle) -> Option<String> {
    let saved = app.state::<AppState>().settings().shortcut;
    working(&saved, |shortcut| {
        hotkey::works(app, hotkey::Action::Capture, shortcut)
    })
}

fn working(saved: &str, works: impl Fn(&str) -> bool) -> Option<String> {
    [saved, CAPTURE_SHORTCUT]
        .into_iter()
        .find(|shortcut| works(shortcut))
        .map(String::from)
}

fn readable(shortcut: &str) -> String {
    let control = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    shortcut.replace("CmdOrCtrl", control)
}

/// The command to bind in the desktop's own keyboard settings, when the
/// shortcut cannot work. The shortcut library only knows X11: on Wayland it
/// reports success, and the desktop never passes the keys on.
pub fn wayland_command() -> Option<String> {
    on_wayland().then(|| command(&std::env::var("APPIMAGE").unwrap_or_default()))
}

pub fn on_wayland() -> bool {
    let variable = |name| std::env::var(name).unwrap_or_default();
    cfg!(target_os = "linux")
        && is_wayland(&variable("XDG_SESSION_TYPE"), &variable("WAYLAND_DISPLAY"))
}

/// The same test as `xcap`, which takes the screenshot.
fn is_wayland(session: &str, display: &str) -> bool {
    session == "wayland" || display.to_lowercase().contains("wayland")
}

/// An AppImage is not on the path, so it has to be named in full. The argument
/// makes the first press capture as well, when it has to start the app.
pub fn command(app_image: &str) -> String {
    let program = if app_image.is_empty() {
        "axio-capture".into()
    } else {
        format!("'{}'", app_image.replace('\'', r"'\''"))
    };
    format!("{program} --capture")
}

/// Show the editor's empty page, which says how to capture, the first time.
/// Later starts stay in the background.
pub fn welcome(app: &AppHandle) {
    app.state::<AppState>().selection.wait();
    overlay::show_editor(app);
    settings::mark_started(app);
}

/// Blocks until the user has answered, so call it off the main thread.
pub fn explain(app: &AppHandle, problem: String) {
    app.state::<AppState>().selection.wait();
    let choose = app
        .dialog()
        .message(problem)
        .title("The capture shortcut does not work")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Open Settings".into(),
            "Not now".into(),
        ))
        .blocking_show();
    if choose {
        overlay::show_settings(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Register against a system where `taken` belongs to other programs.
    fn start(saved: &str, taken: &[&str]) -> (Option<String>, Vec<String>) {
        let mut registered = Vec::new();
        let problem = shortcut(saved, |shortcut| {
            hotkey::parse(shortcut)?;
            if taken.contains(&shortcut) {
                return Err("already registered".into());
            }
            registered.push(shortcut.to_string());
            Ok(())
        });
        (problem, registered)
    }

    #[test]
    fn a_shortcut_that_works_needs_no_message() {
        assert_eq!(start("Alt+F9", &[]), (None, vec!["Alt+F9".into()]));
    }

    /// The defect in 0.1.1: the app ended at every start without a message.
    #[test]
    fn a_taken_default_shortcut_does_not_keep_the_app_from_starting() {
        let (problem, registered) = start(CAPTURE_SHORTCUT, &[CAPTURE_SHORTCUT]);
        let problem = problem.unwrap();
        assert!(registered.is_empty());
        assert!(problem.contains("Another program"), "{problem}");
        assert!(problem.contains("choose Capture region"), "{problem}");
        assert!(!problem.contains("CmdOrCtrl"), "{problem}");
    }

    #[test]
    fn the_default_stands_in_for_a_taken_shortcut_and_the_message_names_both() {
        let (problem, registered) = start("Alt+F9", &["Alt+F9"]);
        let problem = problem.unwrap();
        assert_eq!(registered, [CAPTURE_SHORTCUT]);
        assert!(problem.contains("Alt+F9"), "{problem}");
        assert!(
            problem.contains(&format!("press {}", readable(CAPTURE_SHORTCUT))),
            "{problem}"
        );
    }

    #[test]
    fn a_stand_in_that_is_taken_as_well_is_not_promised() {
        let (problem, registered) = start("Alt+F9", &["Alt+F9", CAPTURE_SHORTCUT]);
        assert!(registered.is_empty());
        assert!(problem.unwrap().contains("choose Capture region"));
    }

    #[test]
    fn the_window_names_only_a_shortcut_that_works() {
        let named = |live: &[&str]| working("Alt+F9", |shortcut| live.contains(&shortcut));
        assert_eq!(named(&["Alt+F9"]).as_deref(), Some("Alt+F9"));
        assert_eq!(
            named(&[CAPTURE_SHORTCUT]).as_deref(),
            Some(CAPTURE_SHORTCUT)
        );
        assert_eq!(named(&[]), None);
    }

    #[test]
    fn a_shortcut_nobody_could_press_does_not_blame_another_program() {
        let problem = start("NotAKey", &[]).0.unwrap();
        assert!(problem.contains("not a valid shortcut"), "{problem}");
        assert!(!problem.contains("Another program"), "{problem}");
    }

    #[test]
    fn wayland_is_recognised_like_the_screenshot_library_does() {
        assert!(is_wayland("wayland", ""));
        assert!(is_wayland("", "wayland-0"));
        assert!(!is_wayland("x11", ""));
        assert!(!is_wayland("", ""));
    }

    #[test]
    fn an_app_image_is_named_in_full_and_quoted() {
        assert_eq!(command(""), "axio-capture --capture");
        assert_eq!(
            command("/apps/Kim's tools/Axio.AppImage"),
            r"'/apps/Kim'\''s tools/Axio.AppImage' --capture"
        );
    }
}

//! Clipboard history on a Mac: looking at the system clipboard while somebody
//! has it turned on, and what the shelf's window may ask for. While it is off
//! or paused there is no thread and nothing looks at the clipboard at all.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::clips::{self, Line, Skip};
use crate::shelf_window::shelf_only;
use crate::state::AppState;
use crate::{commands, shelf};

/// Elsewhere there is no switch for it.
const SUPPORTED: bool = cfg!(target_os = "macos");

/// Follow the settings: start, stop, or forget what they rule out.
pub fn apply(app: &AppHandle) {
    let state = app.state::<AppState>();
    let toolkit = state.toolkit();
    let next = if SUPPORTED {
        toolkit.history()
    } else {
        clips::State::Off
    };
    let session = state.clips().set(next, &toolkit.clipboard_skip);
    #[cfg(target_os = "macos")]
    if let Some(session) = session {
        mac::watch(app.clone(), session);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = session;
    changed(app);
}

/// Let clips leave on time while the history is paused.
pub fn sweep(app: &AppHandle) {
    if app.state::<AppState>().clips().expire(shelf::now()) {
        changed(app);
    }
}

fn changed(app: &AppHandle) {
    let _ = app.emit("clips-changed", ());
}

#[derive(Serialize)]
pub struct Clips {
    state: clips::State,
    /// Copies that were not kept, and why the latest was not.
    skipped: u32,
    last: Option<Skip>,
    lines: Vec<Line>,
}

#[tauri::command]
pub fn clips_list(window: WebviewWindow, state: State<'_, AppState>) -> Result<Clips, String> {
    shelf_only(&window)?;
    let mut history = state.clips();
    history.expire(shelf::now());
    Ok(Clips {
        state: history.state(),
        skipped: history.skipped,
        last: history.last,
        lines: history.lines(),
    })
}

/// Put it back on the clipboard. Whether the shelf should close.
#[tauri::command]
pub async fn clips_copy(app: AppHandle, window: WebviewWindow, id: u64) -> Result<bool, String> {
    shelf_only(&window)?;
    let state = app.state::<AppState>();
    let text = state.clips().text(id)?;
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_text(text))
        .map_err(|e| e.to_string())?;
    Ok(state.settings().close_on_copy)
}

#[tauri::command]
pub fn clips_pin(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: u64,
) -> Result<(), String> {
    shelf_only(&window)?;
    state.clips().toggle_pin(id)?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn clips_remove(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: u64,
) -> Result<(), String> {
    shelf_only(&window)?;
    state.clips().remove(id);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn clips_clear(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    pins: bool,
) -> Result<(), String> {
    shelf_only(&window)?;
    state.clips().clear(pins);
    changed(&app);
    Ok(())
}

/// Saved, so a pause lasts until somebody ends it.
#[tauri::command]
pub fn clips_pause(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    paused: bool,
) -> Result<(), String> {
    shelf_only(&window)?;
    let mut toolkit = state.toolkit();
    toolkit.clipboard_paused = paused;
    commands::store_toolkit(&app, toolkit).map(|_| ())
}

/// Never read copies from the app this one came from, and forget the ones
/// that were kept. When it may be one of several, all of them. Answers with
/// their names.
#[tauri::command]
pub fn clips_exclude(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: u64,
) -> Result<String, String> {
    shelf_only(&window)?;
    let apps = state.clips().apps(id);
    if apps.is_empty() {
        return Err("macOS did not say which app this came from.".into());
    }
    let names = apps.join(" or ");
    let mut toolkit = state.toolkit();
    toolkit.clipboard_skip.extend(apps);
    commands::store_toolkit(&app, toolkit)?;
    Ok(names)
}

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::LazyLock;
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::time::Duration;

    use objc2_app_kit::{
        NSPasteboard, NSPasteboardAccessBehavior, NSPasteboardTypeString, NSWorkspace,
    };
    use tauri::{AppHandle, Manager};

    use crate::clips::{self, Board, Source, Text, Watch};
    use crate::shelf;
    use crate::state::AppState;

    /// macOS has no event for a new copy, only a number that rises.
    const EVERY: Duration = Duration::from_millis(500);

    /// Runs until the history is paused, turned off or started again.
    pub fn watch(app: AppHandle, session: u64) {
        std::thread::spawn(move || {
            let state = app.state::<AppState>();
            let mut watch = Watch::default();
            let general = NSPasteboard::generalPasteboard();
            while state.clips().is_running(session) {
                // In this order, so an app that copies and leaves in between
                // is still noted.
                let in_front = front();
                let count = general.changeCount() as i64;
                if let Some(seen) = watch.look(count, in_front) {
                    let skip = state.toolkit().clipboard_skip;
                    // macOS may ask the user first, and the read waits for the
                    // answer. On the main thread that would stop the app. A
                    // thread of its own also frees what AppKit leaves behind.
                    let (answer, reading) = mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = answer.send(clips::read(&System, count, &skip, seen));
                    });
                    let copy = loop {
                        match reading.recv_timeout(EVERY) {
                            Ok(copy) => break copy,
                            // The next copy may be made before the answer.
                            Err(RecvTimeoutError::Timeout) if state.clips().is_running(session) => {
                                watch.see(front());
                            }
                            Err(_) => break None,
                        }
                    };
                    if let Some(copy) = copy {
                        state.clips().record(session, copy, shelf::now());
                        super::changed(&app);
                    }
                }
                super::sweep(&app);
                std::thread::sleep(EVERY);
            }
        });
    }

    /// The app in front, asked for on a thread of its own: this happens twice
    /// a second for days, and a thread frees what AppKit leaves behind only
    /// when it ends.
    fn front() -> Option<Source> {
        std::thread::spawn(|| System.source()).join().ok().flatten()
    }

    /// The general pasteboard, asked for each time: AppKit has only one.
    struct System;

    impl Board for System {
        fn change_count(&self) -> i64 {
            NSPasteboard::generalPasteboard().changeCount() as i64
        }

        fn blocked(&self) -> bool {
            *KNOWS_ACCESS
                && NSPasteboard::generalPasteboard().accessBehavior()
                    == NSPasteboardAccessBehavior::AlwaysDeny
        }

        fn kinds(&self) -> Vec<String> {
            NSPasteboard::generalPasteboard()
                .types()
                .map(|kinds| kinds.iter().map(|kind| kind.to_string()).collect())
                .unwrap_or_default()
        }

        fn source(&self) -> Option<Source> {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            let text = |text: Option<_>| text.map_or_else(String::new, |t| ToString::to_string(&t));
            Some(Source {
                name: text(app.localizedName()),
                id: text(app.bundleIdentifier()),
            })
        }

        fn text(&self) -> Text {
            // SAFETY: a constant AppKit defines.
            let kind = unsafe { NSPasteboardTypeString };
            match NSPasteboard::generalPasteboard().stringForType(kind) {
                None => Text::Missing,
                // At most two units to a character, so this cannot be kept.
                Some(text) if text.length() > 2 * clips::MAX_CHARS => Text::TooLong,
                Some(text) => Text::Words(text.to_string()),
            }
        }
    }

    /// `accessBehavior` came with macOS 15.4; asking an older one would crash.
    static KNOWS_ACCESS: LazyLock<bool> = LazyLock::new(|| {
        std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .is_ok_and(|version| at_least(&String::from_utf8_lossy(&version.stdout), (15, 4)))
    });

    fn at_least(version: &str, wanted: (u32, u32)) -> bool {
        let mut parts = version.trim().split('.').map(|part| part.parse().ok());
        match (parts.next().flatten(), parts.next().flatten()) {
            (Some(major), minor) => (major, minor.unwrap_or(0)) >= wanted,
            _ => false,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_version_is_compared_by_number() {
            for (version, known) in [
                ("15.4", true),
                ("15.10.1\n", true),
                ("27.4", true),
                ("26", true),
                ("15.3.2", false),
                ("12.0", false),
                ("", false),
            ] {
                assert_eq!(at_least(version, (15, 4)), known, "{version}");
            }
        }
    }
}

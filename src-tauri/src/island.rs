//! A small window at the notch, or under the menu bar without one, that says
//! how many captures the shelf holds and opens it. It holds nothing itself and
//! exists only while it is turned on. The tray, the shortcut and the command
//! line open the same shelf.

use std::sync::Mutex;

use serde::Serialize;
use tauri::window::Color;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

use crate::placement::{self, Frame, Notch};
use crate::shelf_window;
use crate::state::AppState;

pub const ISLAND_LABEL: &str = "island";
/// Windows and Linux have the tray where a Mac has the notch.
const SUPPORTED: bool = cfg!(target_os = "macos");

/// Open, move or close it so it matches the settings and the displays. Does
/// nothing during a capture, which hides it and calls this when it ends.
pub fn apply(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<AppState>();
        let window = handle.get_webview_window(ISLAND_LABEL);
        if !SUPPORTED || !state.toolkit().island {
            if let Some(window) = window {
                let _ = window.destroy();
            }
            return;
        }
        if state.selection.active() {
            return;
        }
        let window = match window.map_or_else(|| open(&handle), Ok) {
            Ok(window) => window,
            Err(error) => {
                eprintln!("axio-capture: island window: {error}");
                return;
            }
        };
        place(&window);
        let _ = window.show();
    });
}

/// Whether it was on show and has to leave the screen before a capture.
pub fn hide(app: &AppHandle) -> bool {
    app.get_webview_window(ISLAND_LABEL)
        .is_some_and(|window| window.is_visible().unwrap_or(false) && window.hide().is_ok())
}

fn open(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let mut builder =
        WebviewWindowBuilder::new(app, ISLAND_LABEL, WebviewUrl::App("island.html".into()))
            .title("Shelf")
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            // Typing goes on in whatever app is in front.
            .focusable(false)
            .focused(false)
            .accept_first_mouse(true)
            .background_color(Color(0, 0, 0, 255))
            .content_protected(true)
            .visible(false);
    if let Some(frame) = target(app, Notch::default()) {
        builder = builder
            .inner_size(frame.width, frame.height)
            .position(frame.x, frame.y);
    }
    let window = builder.build()?;
    #[cfg(target_os = "macos")]
    settle(&window);
    let this = window.clone();
    window.on_window_event(move |event| {
        // macOS moves it to another display when its own is unplugged.
        if matches!(
            event,
            WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            place(&this);
        }
    });
    Ok(window)
}

/// Where it belongs on the main display.
fn target(app: &AppHandle, notch: Notch) -> Option<Frame> {
    let monitor = app.primary_monitor().ok().flatten()?;
    let scale = monitor.scale_factor();
    let work = monitor.work_area();
    Some(placement::island(
        Frame::logical(*monitor.position(), *monitor.size(), scale),
        Frame::logical(work.position, work.size, scale),
        notch,
    ))
}

/// The last move, from and to. Moving the window reports a move, so a system
/// that puts it back must not turn that into a loop.
struct Moves(Option<(Frame, Frame)>);

impl Moves {
    fn allow(&mut self, current: Frame, target: Frame) -> bool {
        if current.is_near(&target) {
            self.0 = None;
            return false;
        }
        self.0.replace((current, target)) != Some((current, target))
    }
}

fn place(window: &WebviewWindow) {
    let Some(target) = target(window.app_handle(), notch(window)) else {
        return;
    };
    let (Ok(position), Ok(size), Ok(scale)) = (
        window.outer_position(),
        window.inner_size(),
        window.scale_factor(),
    ) else {
        return;
    };
    static MOVES: Mutex<Moves> = Mutex::new(Moves(None));
    let current = Frame::logical(position, size, scale);
    if !MOVES.lock().expect("island lock").allow(current, target) {
        return;
    }
    // In this order: resizing on macOS keeps the bottom edge where it is.
    let _ = window.set_size(LogicalSize::new(target.width, target.height));
    let _ = window.set_position(LogicalPosition::new(target.x, target.y));
}

/// Stay on every desktop, out of full-screen apps, and on show when the app
/// hides itself to give the focus back.
#[cfg(target_os = "macos")]
fn settle(window: &WebviewWindow) {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};

    if let Ok(ptr) = window.ns_window() {
        // SAFETY: `ns_window` returns the live NSWindow backing this tauri
        // window, and `apply` runs on the main thread.
        let ns_window: &NSWindow = unsafe { &*ptr.cast::<NSWindow>() };
        ns_window.setCanHide(false);
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenNone,
        );
    }
}

/// The main display's notch, once the window is on that display.
#[cfg(target_os = "macos")]
fn notch(window: &WebviewWindow) -> Notch {
    use objc2_app_kit::NSWindow;

    let Ok(ptr) = window.ns_window() else {
        return Notch::default();
    };
    // SAFETY: as in `settle`; window events arrive on the main thread too.
    let ns_window: &NSWindow = unsafe { &*ptr.cast::<NSWindow>() };
    match ns_window.screen() {
        // AppKit puts the main display at the origin.
        Some(screen) if screen.frame().origin.x == 0.0 && screen.frame().origin.y == 0.0 => Notch {
            left: screen.auxiliaryTopLeftArea().size.width,
            right: screen.auxiliaryTopRightArea().size.width,
            height: screen.safeAreaInsets().top,
        },
        _ => Notch::default(),
    }
}

#[cfg(not(target_os = "macos"))]
fn notch(_window: &WebviewWindow) -> Notch {
    Notch::default()
}

fn island_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == ISLAND_LABEL {
        Ok(())
    } else {
        Err("Only the island can do that".into())
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Counts {
    captures: usize,
    /// Neither copied nor saved.
    waiting: usize,
}

fn counts(state: &AppState) -> Counts {
    let shelf = state.shelf();
    Counts {
        captures: shelf.items().count(),
        waiting: shelf.items().filter(|item| !item.used()).count(),
    }
}

#[tauri::command]
pub fn island_counts(window: WebviewWindow, state: State<'_, AppState>) -> Result<Counts, String> {
    island_only(&window)?;
    Ok(counts(&state))
}

#[tauri::command]
pub fn island_open(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    island_only(&window)?;
    shelf_window::toggle(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shelf::Export;

    #[test]
    fn it_moves_when_it_has_to_and_never_fights_the_system() {
        let frame = |x| Frame {
            x,
            y: 0.0,
            width: 120.0,
            height: 20.0,
        };
        let mut moves = Moves(None);
        assert!(moves.allow(frame(0.0), frame(500.0)));
        assert!(!moves.allow(frame(0.0), frame(500.0)), "it was put back");
        assert!(moves.allow(frame(0.0), frame(900.0)), "the display changed");
        assert!(!moves.allow(frame(900.4), frame(900.0)), "it is there");
        // Turned off and on again, it opens where it did the first time.
        assert!(moves.allow(frame(0.0), frame(900.0)));
    }

    #[test]
    fn it_counts_captures_and_the_ones_that_are_still_work() {
        let state = AppState::default();
        assert_eq!(
            counts(&state),
            Counts {
                captures: 0,
                waiting: 0
            }
        );
        let used = state.shelf().add(vec![1], 1);
        let edition = state.shelf().get(used).unwrap().edition();
        state.shelf().exported(used, edition, Export::Clipboard, 1);
        state.shelf().add(vec![1], 1);
        assert_eq!(
            counts(&state),
            Counts {
                captures: 2,
                waiting: 1
            }
        );
    }
}

//! The capture flow: freeze every monitor, put a borderless overlay window on
//! each, and turn the confirmed selection into the editor's image.

use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::capture;
use crate::placement::{EDITOR_MAX, EDITOR_MIN, Frame};
use crate::state::{AppState, FocusTarget, ScreenGeometry};
use crate::{island, shelf, shelf_window};

pub const EDITOR_LABEL: &str = "editor";
const OVERLAY_PREFIX: &str = "overlay-";

/// Hotkey, tray and second-instance entry point. Never blocks the caller.
/// Ignored while a capture is in progress, and while an update or a move is
/// installing, which would cut it short.
pub fn begin_capture(app: AppHandle) {
    if !app.state::<AppState>().selection.begin() {
        return;
    }

    std::thread::spawn(move || {
        let state = app.state::<AppState>();

        if crate::permission::ensure_screen_capture(&app).is_err() {
            end_selection(&app);
            return;
        }

        // Say so before the screen freezes, while nothing is lost yet.
        if !state.shelf().has_room(shelf::now()) {
            end_selection(&app);
            explain_full(&app);
            return;
        }

        // Capture's own windows must not appear in its screenshots.
        let editor_visible = editor_visible(&app);
        state
            .editor_was_visible
            .store(editor_visible, Ordering::SeqCst);
        if editor_visible {
            if let Some(editor) = app.get_webview_window(EDITOR_LABEL) {
                let _ = editor.hide();
            }
        }
        let island_visible = island::hide(&app);
        if shelf_window::close(&app) || editor_visible || island_visible {
            std::thread::sleep(Duration::from_millis(250));
        }

        let screens = match capture::grab_screens() {
            Ok(screens) => screens,
            Err(error) => {
                end_selection(&app);
                restore_focus(&app);
                app.dialog()
                    .message(format!("{error:#}\n\n{}", capture::REFUSED))
                    .title("Capture failed")
                    .kind(MessageDialogKind::Error)
                    .blocking_show();
                return;
            }
        };

        let geometries: Vec<ScreenGeometry> = screens.iter().map(|s| s.geometry).collect();
        *state.screens.lock().expect("screens lock") = screens;

        let handle = app.clone();
        let result = app.run_on_main_thread(move || {
            #[cfg(target_os = "macos")]
            unhide(&handle);
            let state = handle.state::<AppState>();
            let pointer = shelf_window::pointer(&handle);
            let keyboard = keyboard_display(&geometries, pointer);
            *state.keyboard.lock().expect("keyboard lock") = keyboard;
            let mut opened = Vec::new();
            for geometry in geometries {
                match open_overlay(&handle, geometry, keyboard == Some(geometry.index)) {
                    Ok(()) => opened.push(geometry),
                    Err(error) => {
                        eprintln!("axio-capture: overlay window {}: {error}", geometry.index);
                    }
                }
            }
            // Without an overlay nothing would ever end this capture, and an
            // update or a move waits for its end.
            if opened.is_empty() {
                return cancel(&handle);
            }
            let keyboard = keyboard_display(&opened, pointer);
            *state.keyboard.lock().expect("keyboard lock") = keyboard;
        });
        if result.is_err() {
            finish(&app);
        }
    });
}

fn explain_full(app: &AppHandle) {
    shelf_window::show(app);
    app.dialog()
        .message(shelf::FULL)
        .title("No room for another capture")
        .kind(MessageDialogKind::Warning)
        .show(|_| {});
}

/// A monitor in the logical units the window builder takes.
pub fn logical(geometry: ScreenGeometry) -> Frame {
    // xcap already reports macOS monitors in points.
    let scale = if cfg!(target_os = "macos") {
        1.0
    } else {
        f64::from(geometry.scale_factor.max(0.01))
    };
    Frame {
        x: f64::from(geometry.x) / scale,
        y: f64::from(geometry.y) / scale,
        width: f64::from(geometry.width) / scale,
        height: f64::from(geometry.height) / scale,
    }
}

fn label(index: usize) -> String {
    format!("{OVERLAY_PREFIX}{index}")
}

fn open_overlay(app: &AppHandle, geometry: ScreenGeometry, focused: bool) -> tauri::Result<()> {
    let label = label(geometry.index);
    let url = WebviewUrl::App(format!("overlay.html?monitor={}", geometry.index).into());

    // Size and position go through the builder, in logical units, so the
    // window is created at its final frame. Setting them afterwards is
    // asynchronous on macOS and `setContentSize` keeps the bottom-left corner
    // fixed, so a position-then-size sequence pushes the top edge off-screen.
    let frame = logical(geometry);

    let window = WebviewWindowBuilder::new(app, &label, url)
        .title("Axio Capture")
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .accept_first_mouse(true)
        .focused(focused)
        .position(frame.x, frame.y)
        .inner_size(frame.width, frame.height)
        // Shown by `overlay_show` once the page has drawn the frozen screen,
        // so the user never sees a blank window flash.
        .visible(false)
        .build()?;

    #[cfg(not(target_os = "macos"))]
    {
        // Physical units are exact on Windows and X11; size before position.
        window.set_size(tauri::PhysicalSize::new(geometry.width, geometry.height))?;
        window.set_position(tauri::PhysicalPosition::new(geometry.x, geometry.y))?;
    }
    #[cfg(target_os = "macos")]
    raise_above_menu_bar(&window);
    // Closed by the system rather than by its page, for example with Alt+F4.
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            cancel(&handle);
        }
    });
    Ok(())
}

/// The display whose overlay takes the keyboard: the one the pointer is on, or
/// else the first. The pointer is in the units of the geometry.
fn keyboard_display(geometries: &[ScreenGeometry], pointer: Option<(f64, f64)>) -> Option<usize> {
    let is_pointed = |display: &&ScreenGeometry| {
        pointer.is_some_and(|(x, y)| {
            let (left, top) = (f64::from(display.x), f64::from(display.y));
            (left..left + f64::from(display.width)).contains(&x)
                && (top..top + f64::from(display.height)).contains(&y)
        })
    };
    let display = geometries.iter().find(is_pointed);
    display.or(geometries.first()).map(|display| display.index)
}

fn takes_keyboard(keyboard: Option<usize>, overlay: &str) -> bool {
    keyboard.is_some_and(|index| label(index) == overlay)
}

/// Show an overlay whose page has drawn the screen. The pages finish in any
/// order, and one that took the keyboard late would clear a frame somebody
/// had already placed on another display.
pub fn reveal(window: &WebviewWindow) -> tauri::Result<()> {
    let state = window.state::<AppState>();
    let keyboard = *state.keyboard.lock().expect("keyboard lock");
    if takes_keyboard(keyboard, window.label()) {
        window.show()?;
        #[cfg(target_os = "linux")]
        return focus_once_visible(window.clone());
        #[cfg(not(target_os = "linux"))]
        return window.set_focus();
    }
    // `show` would give it the keyboard as well on macOS. Elsewhere it was
    // created without the focus, which its first `show` respects.
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWindow;

        let this = window.clone();
        window.run_on_main_thread(move || {
            if let Ok(ptr) = this.ns_window() {
                // SAFETY: as in `raise_above_menu_bar`.
                let ns_window: &NSWindow = unsafe { &*ptr.cast::<NSWindow>() };
                ns_window.orderFrontRegardless();
            }
        })
    }
    #[cfg(not(target_os = "macos"))]
    window.show()
}

/// GTK shows a window after the call that asked for it has returned, and the
/// window library drops a request for the focus until then. Without the focus
/// Escape and the arrow keys do nothing before a click.
#[cfg(target_os = "linux")]
fn focus_once_visible(window: WebviewWindow) -> tauri::Result<()> {
    std::thread::spawn(move || {
        for _ in 0..100 {
            match window.is_visible() {
                Ok(false) => std::thread::sleep(Duration::from_millis(10)),
                Ok(true) => break,
                Err(_) => return,
            }
        }
        let _ = window.set_focus();
    });
    Ok(())
}

/// Log where an overlay actually ended up, for placement bugs.
pub fn log_placement(window: &WebviewWindow) {
    let position = window
        .outer_position()
        .map(|p| (p.x, p.y))
        .unwrap_or((0, 0));
    let size = window
        .outer_size()
        .map(|s| (s.width, s.height))
        .unwrap_or((0, 0));
    let scale = window.scale_factor().unwrap_or(0.0);
    eprintln!(
        "axio-capture: {} placed at physical ({}, {}) {}x{} scale {scale}",
        window.label(),
        position.0,
        position.1,
        size.0,
        size.1
    );
}

/// A borderless always-on-top window still sits below the menu bar and the
/// Dock. Screen-saver level covers both; the collection behaviour lets the
/// overlay appear over a full-screen app's Space instead of switching away.
#[cfg(target_os = "macos")]
fn raise_above_menu_bar(window: &WebviewWindow) {
    use objc2_app_kit::{NSScreenSaverWindowLevel, NSWindow, NSWindowCollectionBehavior};

    let window = window.clone();
    let _ = window.clone().run_on_main_thread(move || {
        if let Ok(ptr) = window.ns_window() {
            // SAFETY: `ns_window` returns the live NSWindow backing this
            // tauri window, and we are on the main thread.
            let ns_window: &NSWindow = unsafe { &*ptr.cast::<NSWindow>() };
            ns_window.setLevel(NSScreenSaverWindowLevel);
            ns_window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
        }
    });
}

pub fn overlay_windows(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows()
        .into_iter()
        .filter(|(label, _)| label.starts_with(OVERLAY_PREFIX))
        .map(|(_, window)| window)
        .collect()
}

/// Tear the overlays down and release the frozen screens.
pub fn finish(app: &AppHandle) {
    for window in overlay_windows(app) {
        let _ = window.destroy();
    }
    let state = app.state::<AppState>();
    state.screens.lock().expect("screens lock").clear();
    end_selection(app);
}

fn end_selection(app: &AppHandle) {
    app.state::<AppState>().selection.end();
    island::apply(app);
}

/// End the capture without a selection and give the focus back.
pub fn cancel(app: &AppHandle) {
    finish(app);
    restore_focus(app);
}

pub fn editor_visible(app: &AppHandle) -> bool {
    app.get_webview_window(EDITOR_LABEL)
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
pub fn unhide(app: &AppHandle) {
    if objc2_app_kit::NSRunningApplication::currentApplication().isHidden() {
        let _ = app.show();
    }
}

pub fn restore_focus(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<AppState>();
        if state.selection.active() {
            return;
        }
        #[cfg(target_os = "macos")]
        let active = objc2_app_kit::NSRunningApplication::currentApplication().isActive();
        #[cfg(not(target_os = "macos"))]
        let active = false;
        match state.dismissal_focus(active) {
            FocusTarget::Editor => {
                if let Some(editor) = handle.get_webview_window(EDITOR_LABEL) {
                    let _ = editor.show();
                    let _ = editor.set_focus();
                }
            }
            FocusTarget::PreviousApp => {
                // Closing the last window of an accessory app leaves it active.
                // Let AppKit select the previous app without forcing it forward.
                #[cfg(target_os = "macos")]
                let _ = handle.hide();
            }
            FocusTarget::Unchanged => {}
        }
    });
}

/// Open the editor on the current capture, or tell an existing one to reload.
pub fn show_editor(app: &AppHandle) {
    open_editor(app, None);
}

/// The same editor beside what was just captured. One that is already open
/// stays where the user put it.
pub fn show_preview(app: &AppHandle, frame: Frame) {
    open_editor(app, Some(frame));
}

fn open_editor(app: &AppHandle, frame: Option<Frame>) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        #[cfg(target_os = "macos")]
        unhide(&handle);
        if let Some(window) = handle.get_webview_window(EDITOR_LABEL) {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            let _ = window.emit("capture-new", ());
            return;
        }
        // The Dock icon may need to appear before the window does (macOS
        // cannot focus a window of an accessory app the same way).
        let dock_mode = handle.state::<AppState>().settings().dock_icon;
        if dock_mode != crate::settings::DockIcon::Never {
            #[cfg(target_os = "macos")]
            let _ = handle.set_activation_policy(tauri::ActivationPolicy::Regular);
        }
        let builder =
            WebviewWindowBuilder::new(&handle, EDITOR_LABEL, WebviewUrl::App("index.html".into()))
                .title("Axio Capture")
                .min_inner_size(EDITOR_MIN.0, EDITOR_MIN.1);
        let builder = match frame {
            Some(frame) => builder
                .inner_size(frame.width, frame.height)
                .position(frame.x, frame.y),
            None => builder.inner_size(EDITOR_MAX.0, EDITOR_MAX.1).center(),
        };
        match builder.build() {
            Ok(window) => {
                let this = window.clone();
                // close_editor retains the draft in memory before destroying the window.
                window.on_window_event(move |event| match event {
                    // Dropping an image file onto the editor opens it.
                    tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
                        if let Some(path) = paths.first() {
                            open_file(this.app_handle(), path);
                        }
                    }
                    // With no window left, drop back to a menu-bar-only app.
                    tauri::WindowEvent::Destroyed => {
                        let app = this.app_handle().clone();
                        app.state::<AppState>().shelf().release();
                        // Hiding the app would take an open shelf with it. The
                        // shelf gets the focus by itself then.
                        if !shelf_window::is_visible(&app) {
                            restore_focus(&app);
                        }
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(100));
                            let mode = app.state::<AppState>().settings().dock_icon;
                            crate::settings::apply_dock_icon(&app, mode);
                        });
                    }
                    _ => {}
                });
                let _ = window.set_focus();
            }
            Err(error) => eprintln!("axio-capture: editor window: {error}"),
        }
    });
}

/// Bring the editor up (with or without a capture) and open its settings panel.
pub fn show_settings(app: &AppHandle) {
    show_editor(app);
    let handle = app.clone();
    // The window may have just been created; give its page a moment to attach
    // the listener. Events to a window that has not loaded are dropped.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        if let Some(window) = handle.get_webview_window(EDITOR_LABEL) {
            let _ = window.emit("open-settings", ());
        }
    });
}

/// Put an image file on the shelf and show it in the editor.
pub fn open_file(app: &AppHandle, path: &std::path::Path) {
    match capture::load_file(path) {
        Ok(png) => {
            let added = app
                .state::<AppState>()
                .shelf()
                .add_if_room(png, shelf::now());
            if added.is_none() {
                return explain_full(app);
            }
            shelf_window::changed(app);
            show_editor(app);
        }
        Err(error) => {
            let message = format!("{error:#}");
            let app = app.clone();
            std::thread::spawn(move || {
                app.dialog()
                    .message(message)
                    .title("Could not open image")
                    .kind(MessageDialogKind::Error)
                    .blocking_show();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two displays side by side, the second one left of the first.
    fn displays() -> [ScreenGeometry; 2] {
        [(0, 0), (1, -1280)].map(|(index, x)| ScreenGeometry {
            index,
            x,
            y: 0,
            width: 1280,
            height: 800,
            scale_factor: 2.0,
        })
    }

    /// The pages finish drawing in any order, and the last one used to win.
    #[test]
    fn one_overlay_takes_the_keyboard_whichever_is_ready_first() {
        for (pointer, expected) in [
            (Some((10.0, 10.0)), 0),
            (Some((-1.0, 799.0)), 1),
            (Some((5000.0, 10.0)), 0),
            (None, 0),
        ] {
            let keyboard = keyboard_display(&displays(), pointer);
            for ready in [[0, 1], [1, 0]] {
                let taken: Vec<usize> = ready
                    .into_iter()
                    .filter(|index| takes_keyboard(keyboard, &label(*index)))
                    .collect();
                assert_eq!(taken, [expected], "{pointer:?}, {ready:?}");
            }
        }
    }

    #[test]
    fn a_display_without_an_overlay_is_not_given_the_keyboard() {
        let [_, second] = displays();
        assert_eq!(keyboard_display(&[second], Some((10.0, 10.0))), Some(1));
        assert_eq!(keyboard_display(&[], None), None);
    }
}

//! The shelf's window and what it may ask for. It gets finished pictures and
//! counts, never an original or the marks themselves.

use std::time::Duration;

use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::picture::Final;
use crate::placement::{self, Frame};
use crate::shelf::{self, Edition, Export, Item};
use crate::state::AppState;
use crate::{clipboard, commands, export, island, overlay};

pub const SHELF_LABEL: &str = "shelf";
const THUMBNAIL: u32 = 320;
const SWEEP_EVERY: Duration = Duration::from_secs(5 * 60);

/// Tell every window that shows the shelf to read it again.
pub fn changed(app: &AppHandle) {
    let _ = app.emit("shelf-changed", ());
}

/// Let used captures and old clips leave on time when nobody looks.
pub fn sweep(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(SWEEP_EVERY);
            if app.state::<AppState>().shelf().expire(shelf::now()) {
                changed(&app);
            }
            clipboard::sweep(&app);
            // The displays may have been rearranged without moving it.
            island::apply(&app);
        }
    });
}

/// Tray, shortcut and command-line entry point.
pub fn show(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // It would sit over the selection and end up in the next picture.
        if handle.state::<AppState>().selection.active() {
            return;
        }
        #[cfg(target_os = "macos")]
        overlay::unhide(&handle);
        if let Some(window) = handle.get_webview_window(SHELF_LABEL) {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            return;
        }
        if let Err(error) = open(&handle) {
            eprintln!("axio-capture: shelf window: {error}");
        }
    });
}

/// The shortcut closes the shelf it opened.
pub fn toggle(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let focused = handle
            .get_webview_window(SHELF_LABEL)
            .is_some_and(|window| window.is_focused().unwrap_or(false));
        if !(focused && close(&handle)) {
            show(&handle);
        }
    });
}

fn open(app: &AppHandle) -> tauri::Result<()> {
    let mut builder =
        WebviewWindowBuilder::new(app, SHELF_LABEL, WebviewUrl::App("shelf.html".into()))
            .title("Shelf")
            .min_inner_size(320.0, 280.0)
            .always_on_top(true)
            .skip_taskbar(true)
            // Capture hides it first; this covers other screenshot tools that
            // respect the request.
            .content_protected(true);
    builder = match active_work_area(app) {
        Some(area) => {
            let frame = placement::shelf(area);
            builder
                .inner_size(frame.width, frame.height)
                .position(frame.x, frame.y)
        }
        None => builder.inner_size(400.0, 520.0).center(),
    };
    let window = builder.build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            // The editor gets the focus by itself when it is on show.
            if !overlay::editor_visible(&handle) {
                overlay::restore_focus(&handle);
            }
        }
    });
    window.set_focus()
}

/// Where the pointer is, in the units displays are looked up in.
pub fn pointer(app: &AppHandle) -> Option<(f64, f64)> {
    let at = app.cursor_position().ok()?;
    // macOS scales the pointer by the primary display and looks displays up
    // in points; the others use physical pixels for both.
    #[cfg(target_os = "macos")]
    let at = at.to_logical::<f64>(app.primary_monitor().ok().flatten()?.scale_factor());
    Some((at.x, at.y))
}

/// The usable part of the display the pointer is on, in logical units.
fn active_work_area(app: &AppHandle) -> Option<Frame> {
    let pointed = pointer(app).and_then(|(x, y)| app.monitor_from_point(x, y).ok().flatten());
    let monitor = pointed.or_else(|| app.primary_monitor().ok().flatten())?;
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    Some(Frame::logical(area.position, area.size, scale))
}

pub fn is_visible(app: &AppHandle) -> bool {
    app.get_webview_window(SHELF_LABEL)
        .is_some_and(|window| window.is_visible().unwrap_or(false))
}

/// Close it without keeping the focus from the app the user came from.
pub fn close(app: &AppHandle) -> bool {
    app.get_webview_window(SHELF_LABEL)
        .is_some_and(|window| window.destroy().is_ok())
}

pub fn shelf_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == SHELF_LABEL {
        Ok(())
    } else {
        Err("Only the shelf can do that".into())
    }
}

/// What the shelf says about a capture.
#[derive(Debug, PartialEq, Serialize)]
pub struct Card {
    id: u64,
    revision: u64,
    taken: u64,
    width: u32,
    height: u32,
    marks: usize,
    covers: usize,
    /// Whether there is a finished picture to show, copy or save.
    ready: bool,
    used: bool,
    pinned: bool,
    open: bool,
    /// Milliseconds since 1970, or none while it stays.
    leaves: Option<u64>,
}

impl Card {
    fn new(item: &Item, open: bool) -> Self {
        let (width, height) = item.original.size();
        let marks = item.marks();
        Self {
            id: item.id,
            revision: item.revision(),
            taken: item.taken,
            width,
            height,
            marks: marks.as_ref().map_or(0, |marks| marks.count),
            covers: marks.as_ref().map_or(0, |marks| marks.covers.len()),
            ready: item.is_ready(),
            used: item.used(),
            pinned: item.pinned,
            open,
            leaves: item.leaves().filter(|_| !open),
        }
    }
}

#[tauri::command]
pub fn shelf_list(window: WebviewWindow, state: State<'_, AppState>) -> Result<Vec<Card>, String> {
    shelf_only(&window)?;
    let mut shelf = state.shelf();
    shelf.expire(shelf::now());
    Ok(shelf
        .items()
        .map(|item| Card::new(item, shelf.is_open(item.id)))
        .collect())
}

/// The picture to hand out, and which marks are in it.
fn finished(state: &AppState, id: u64) -> Result<(Final, Edition), String> {
    let shelf = state.shelf();
    let item = shelf.get(id).ok_or(shelf::GONE)?;
    let picture = item.finished().ok_or(shelf::UNFINISHED)?;
    Ok((picture, item.edition()))
}

#[tauri::command]
pub async fn shelf_thumbnail(
    app: AppHandle,
    window: WebviewWindow,
    id: u64,
) -> Result<Response, String> {
    shelf_only(&window)?;
    let (picture, _) = finished(&app.state(), id)?;
    picture
        .thumbnail(THUMBNAIL)
        .map(Response::new)
        .map_err(|e| format!("{e:#}"))
}

/// Whether the shelf should close, as the editor does after copying.
#[tauri::command]
pub async fn shelf_copy(app: AppHandle, window: WebviewWindow, id: u64) -> Result<bool, String> {
    shelf_only(&window)?;
    let state = app.state::<AppState>();
    let (picture, edition) = finished(&state, id)?;
    export::copy(&picture).map_err(|e| format!("{e:#}"))?;
    state
        .shelf()
        .exported(id, edition, Export::Clipboard, shelf::now());
    changed(&app);
    Ok(state.settings().close_on_copy)
}

/// The path it was saved under.
#[tauri::command]
pub async fn shelf_save(app: AppHandle, window: WebviewWindow, id: u64) -> Result<String, String> {
    shelf_only(&window)?;
    let state = app.state::<AppState>();
    let (picture, edition) = finished(&state, id)?;
    let path = commands::save(&picture, &state.settings())?;
    state
        .shelf()
        .exported(id, edition, Export::File(path.clone()), shelf::now());
    changed(&app);
    Ok(path)
}

/// Async, because a plain command runs inside the page's own call. On Windows
/// a window built there hangs the app.
#[tauri::command]
pub async fn shelf_edit(app: AppHandle, window: WebviewWindow, id: u64) -> Result<(), String> {
    shelf_only(&window)?;
    app.state::<AppState>().shelf().open(id)?;
    overlay::show_editor(&app);
    window.destroy().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn shelf_pin(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: u64,
) -> Result<(), String> {
    shelf_only(&window)?;
    state.shelf().toggle_pin(id)?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn shelf_remove(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    id: u64,
) -> Result<(), String> {
    shelf_only(&window)?;
    state.shelf().remove(id)?;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn shelf_clear(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<(), String> {
    shelf_only(&window)?;
    state.shelf().clear();
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn shelf_close(window: WebviewWindow) -> Result<(), String> {
    shelf_only(&window)?;
    window.destroy().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::press;
    use crate::picture::tests::{COVERED, covered};

    #[test]
    fn a_capture_with_unfinished_marks_offers_nothing_to_copy_or_show() {
        let state = AppState::default();
        let id = state.shelf().add(covered(), 1);
        assert!(finished(&state, id).is_ok());
        state.shelf().mark(id, Some(COVERED.into())).unwrap();
        assert_eq!(
            finished(&state, id).err().as_deref(),
            Some(shelf::UNFINISHED)
        );
        let pressed = press(covered(), (12, 8), Some(COVERED));
        state
            .shelf()
            .finish(id, Some(COVERED.into()), pressed)
            .unwrap();
        assert!(finished(&state, id).is_ok());
        state.shelf().close(id, true, 1);
        state.shelf().remove(id).unwrap();
        assert_eq!(finished(&state, id).err().as_deref(), Some(shelf::GONE));
    }

    /// Only the signature can be checked without a window.
    #[test]
    fn the_editor_is_never_opened_inside_the_page_s_own_call() {
        fn runs_later<F: Future>(_: fn(AppHandle, WebviewWindow, u64) -> F) {}
        runs_later(shelf_edit);
    }

    #[test]
    fn a_card_counts_marks_and_covers_and_says_when_the_capture_leaves() {
        let state = AppState::default();
        let mut shelf = state.shelf();
        let id = shelf.add(covered(), 1);
        shelf.mark(id, Some(COVERED.into())).unwrap();
        let card = Card::new(shelf.get(id).unwrap(), true);
        assert_eq!((card.width, card.height), (12, 8));
        assert_eq!((card.marks, card.covers), (1, 1));
        assert!(!card.ready && !card.used && card.leaves.is_none());

        let edition = shelf.get(id).unwrap().edition();
        shelf.exported(id, edition, Export::Clipboard, 1);
        let card = |open| Card::new(shelf.get(id).unwrap(), open);
        assert_eq!(card(true).leaves, None, "not while the editor shows it");
        assert_eq!(card(false).leaves, Some(1 + shelf::KEEP_MS));
        assert!(card(false).used);
    }
}

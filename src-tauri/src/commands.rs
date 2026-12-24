//! IPC surface. Every command is thin: validate, hand off, answer.

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::hotkey::Action;
use crate::picture::{self, Final, Refused};
use crate::settings::{AfterCapture, Settings};
use crate::shelf::{self, Edition, Export, Exports};
use crate::state::AppState;
use crate::toolkit::{self, Toolkit};
use crate::{
    capture, clipboard, export, hotkey, island, naming, overlay, placement, settings, shelf_window,
    start,
};

#[derive(Serialize)]
pub struct AppInfo {
    pub version: &'static str,
    /// The one that works now, if any.
    pub shortcut: Option<String>,
    pub save_dir: String,
    pub default_save_dir: String,
    pub settings_path: String,
    /// Set where the shortcut cannot work; see `start::wayland_command`.
    pub wayland_command: Option<String>,
}

#[tauri::command]
pub fn app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfo {
    let settings = state.settings();
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        shortcut: start::working_shortcut(&app),
        save_dir: export::save_dir(&settings).display().to_string(),
        default_save_dir: export::default_dir().display().to_string(),
        settings_path: settings::path(&app)
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        wayland_command: start::wayland_command(),
    }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings()
}

/// Validate, apply (the hotkey re-registers immediately), persist.
#[tauri::command]
pub fn set_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<Settings, String> {
    settings.validate()?;
    let previous = state.settings();
    settings::commit(
        &previous,
        &settings,
        |shortcut| hotkey::bind(&app, Action::Capture, Some(shortcut)),
        |next| settings::save(&app, next).map_err(|e| format!("{e:#}")),
    )?;
    if settings.launch_at_login != previous.launch_at_login
        || settings.dock_icon != previous.dock_icon
    {
        settings::apply_system(&app, &settings);
    }
    *state.settings.lock().map_err(|e| e.to_string())? = settings.clone();
    Ok(settings)
}

#[tauri::command]
pub fn get_toolkit(state: State<'_, AppState>) -> Toolkit {
    state.toolkit()
}

#[tauri::command]
pub fn set_toolkit(
    app: AppHandle,
    window: WebviewWindow,
    toolkit: Toolkit,
) -> Result<Toolkit, String> {
    editor_only(&window)?;
    store_toolkit(&app, toolkit)
}

/// `toolkit::commit` has the order and what happens when a step fails. Call
/// this on the main thread.
pub fn store_toolkit(app: &AppHandle, toolkit: Toolkit) -> Result<Toolkit, String> {
    let state = app.state::<AppState>();
    let toolkit = toolkit.tidy();
    toolkit::commit(
        &state.toolkit(),
        &toolkit,
        |now| {
            *state.toolkit.lock().expect("toolkit lock") = now.clone();
            clipboard::apply(app);
        },
        |shortcut| hotkey::bind(app, Action::Shelf, shortcut),
        |next| {
            toolkit::path(app)
                .and_then(|path| toolkit::save(&path, next))
                .map_err(|e| format!("{e:#}"))
        },
    )?;
    island::apply(app);
    Ok(toolkit)
}

/// What a pattern would produce right now, for the settings panel.
#[tauri::command]
pub fn preview_file_name(state: State<'_, AppState>, pattern: String) -> Result<String, String> {
    naming::validate(&pattern)?;
    let settings = state.settings();
    let path = naming::resolve(
        &export::save_dir(&settings),
        &pattern,
        naming::Context {
            width: 1280,
            height: 720,
        },
    )?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn naming_tokens() -> Vec<(String, String)> {
    naming::TOKENS
        .iter()
        .map(|(token, help)| (token.to_string(), help.to_string()))
        .collect()
}

/// Native folder picker for the save location. Async: the dialog blocks.
#[tauri::command]
pub async fn pick_save_dir(app: AppHandle) -> Result<Option<String>, String> {
    let current = export::save_dir(&app.state::<AppState>().settings());
    let picked = app
        .dialog()
        .file()
        .set_directory(current)
        .blocking_pick_folder();
    match picked {
        Some(path) => Ok(Some(
            path.into_path()
                .map_err(|e| e.to_string())?
                .display()
                .to_string(),
        )),
        None => Ok(None),
    }
}

#[tauri::command]
pub fn start_capture(app: AppHandle) {
    overlay::begin_capture(app);
}

/// The frozen screen behind one overlay, as PNG bytes.
#[tauri::command]
pub fn overlay_image(monitor: usize, state: State<'_, AppState>) -> Result<Response, String> {
    let screens = state.screens.lock().map_err(|e| e.to_string())?;
    let screen = screens
        .iter()
        .find(|s| s.index == monitor)
        .ok_or_else(|| format!("no frozen screen for monitor {monitor}"))?;
    Ok(Response::new(screen.png.clone()))
}

/// The overlay page has drawn the screen; reveal it.
#[tauri::command]
pub fn overlay_show(window: WebviewWindow) -> Result<(), String> {
    overlay::reveal(&window).map_err(|e| e.to_string())?;
    overlay::log_placement(&window);
    Ok(())
}

#[tauri::command]
pub fn overlay_cancel(app: AppHandle) {
    overlay::cancel(&app);
}

/// Give the keyboard to the next display's overlay.
#[tauri::command]
pub fn overlay_next(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    let mut windows = overlay::overlay_windows(&app);
    windows.sort_by(|a, b| a.label().cmp(b.label()));
    let at = windows
        .iter()
        .position(|overlay| overlay.label() == window.label())
        .ok_or("Only a capture can do that")?;
    windows[(at + 1) % windows.len()]
        .set_focus()
        .map_err(|e| e.to_string())
}

/// A selection in the overlay's own CSS-pixel space.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn overlay_confirm(
    app: AppHandle,
    monitor: usize,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    view_width: f64,
    view_height: f64,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let selection = capture::Selection {
        x,
        y,
        width,
        height,
    };
    let (cropped, geometry) = {
        let screens = state.screens.lock().map_err(|e| e.to_string())?;
        let screen = screens
            .iter()
            .find(|s| s.index == monitor)
            .ok_or_else(|| format!("no frozen screen for monitor {monitor}"))?;
        let rect = capture::map_selection(
            screen.image.width(),
            screen.image.height(),
            view_width,
            view_height,
            selection,
        )
        .ok_or_else(|| "selection is empty".to_string())?;
        (capture::crop(&screen.image, rect), screen.geometry)
    };

    let png = capture::encode_png(&cropped).map_err(|e| format!("{e:#}"))?;
    let id = state.shelf().add(png, shelf::now());
    shelf_window::changed(&app);

    overlay::finish(&app);
    state.editor_was_visible.store(false, Ordering::SeqCst);

    let settings = state.settings();
    let (copy, save) = match settings.after_capture {
        AfterCapture::Edit => {
            let screen = overlay::logical(geometry);
            let region = placement::region(screen, (view_width, view_height), selection);
            overlay::show_preview(&app, placement::preview(screen, region));
            return Ok(());
        }
        AfterCapture::Copy => (true, false),
        AfterCapture::Save => (false, true),
        AfterCapture::CopySave => (true, true),
    };
    overlay::restore_focus(&app);
    let copy_picture = |picture: &Final| export::copy(picture).map_err(|e| format!("{e:#}"));
    let save_picture = || save_unmarked(&cropped, &settings);
    let delivery = deliver(
        &state,
        id,
        copy.then_some(&copy_picture),
        save.then_some(&save_picture),
    );
    // Nothing is editing it. What was not delivered stays on the shelf as work.
    state.shelf().close(id, true, shelf::now());
    shelf_window::changed(&app);
    if let Some((title, message)) = delivery.problem() {
        // The overlay page is gone, so nobody else would report this.
        app.dialog()
            .message(message)
            .title(title)
            .kind(MessageDialogKind::Error)
            .show(|_| {});
        return Ok(());
    }
    if settings.notify {
        use tauri_plugin_notification::NotificationExt;
        let _ = app
            .notification()
            .builder()
            .title(format!("Captured {}×{}", cropped.width(), cropped.height()))
            .body(delivery.done.join(", "))
            .show();
    }
    Ok(())
}

/// What became of a capture that skips the editor.
#[derive(Debug, Default, PartialEq)]
struct Delivery {
    done: Vec<String>,
    /// The part that failed, and why.
    failed: Vec<(&'static str, String)>,
}

impl Delivery {
    /// The title and the text of the message, when there is something to say.
    fn problem(&self) -> Option<(String, String)> {
        if self.failed.is_empty() {
            return None;
        }
        let (parts, errors): (Vec<_>, Vec<_>) = self
            .failed
            .iter()
            .map(|(part, error)| (*part, error.as_str()))
            .unzip();
        let mut message = errors.join("\n");
        if !self.done.is_empty() {
            message += &format!("\n\nIt was {}.", self.done.join(" and "));
        }
        message += "\n\nThe capture is still on the shelf. Choose Open shelf in the Axio \
                    Capture menu to try again.";
        Some((
            format!("The capture was not {}", parts.join(" or ")),
            message,
        ))
    }
}

type Copy<'a> = &'a dyn Fn(&Final) -> Result<(), String>;
type Save<'a> = &'a dyn Fn() -> Result<String, String>;

/// Copy and save a capture nobody has marked, as the settings ask. One of them
/// failing does not hold up the other, but only both together settle it.
fn deliver(state: &AppState, id: u64, copy: Option<Copy>, save: Option<Save>) -> Delivery {
    let mut delivery = Delivery::default();
    let handed_out = state
        .shelf()
        .get(id)
        .and_then(|item| Some((item.finished()?, item.edition())));
    let Some((picture, edition)) = handed_out else {
        delivery
            .failed
            .push(("copied or saved", shelf::GONE.into()));
        return delivery;
    };
    if let Some(copy) = copy {
        match copy(&picture) {
            Ok(()) => {
                state.shelf().left(id, edition, Export::Clipboard);
                delivery.done.push("copied to the clipboard".into());
            }
            Err(error) => delivery.failed.push(("copied", error)),
        }
    }
    if let Some(save) = save {
        match save() {
            Ok(path) => {
                delivery.done.push(format!("saved to {path}"));
                state.shelf().left(id, edition, Export::File(path));
            }
            Err(error) => delivery.failed.push(("saved", error)),
        }
    }
    if delivery.failed.is_empty() {
        state.shelf().settle(id, edition, shelf::now());
    }
    delivery
}

fn save_unmarked(cropped: &image::RgbaImage, settings: &Settings) -> Result<String, String> {
    let png = capture::encode_png_final(cropped).map_err(|e| format!("{e:#}"))?;
    let picture = picture::press(png, cropped.dimensions(), None).map_err(|e| e.to_string())?;
    export::save_new(&picture, settings, cropped.width(), cropped.height())
        .map(|path| path.display().to_string())
        .map_err(|e| format!("{e:#}"))
}

/// The original and its marks belong to the editor's window alone.
fn editor_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == overlay::EDITOR_LABEL {
        Ok(())
    } else {
        Err("Only the editor can do that".into())
    }
}

#[derive(Serialize)]
pub struct EditorDraft {
    id: u64,
    draft: Option<String>,
    exports: Exports,
}

/// The capture to edit. Asking for it opens it, so it cannot leave the shelf
/// while the editor shows it.
#[tauri::command]
pub fn editor_draft(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<EditorDraft>, String> {
    editor_only(&window)?;
    let mut shelf = state.shelf();
    let Some(id) = shelf.current().map(|item| item.id) else {
        return Ok(None);
    };
    shelf.open(id)?;
    Ok(shelf.get(id).map(|item| EditorDraft {
        id,
        draft: item.draft.clone(),
        exports: item.exports.clone(),
    }))
}

/// Never pair the marks of one capture with another capture's pixels.
#[tauri::command]
pub fn editor_image(
    window: WebviewWindow,
    state: State<'_, AppState>,
    capture_id: u64,
) -> Result<Response, String> {
    editor_only(&window)?;
    let shelf = state.shelf();
    let item = shelf.get(capture_id).ok_or(shelf::GONE)?;
    Ok(Response::new(item.original.for_editor()))
}

/// The marks after every change, so an update, a quit or the next capture
/// knows about them.
#[tauri::command]
pub fn update_draft(
    window: WebviewWindow,
    state: State<'_, AppState>,
    capture_id: u64,
    draft: Option<String>,
) -> Result<(), String> {
    editor_only(&window)?;
    state.shelf().mark(capture_id, draft)
}

/// The flattened picture for the marks `update_draft` sent, for the shelf to
/// hand out later. Refused once they changed again.
#[tauri::command]
pub async fn keep_capture(
    app: AppHandle,
    window: WebviewWindow,
    request: Request<'_>,
) -> Result<(), String> {
    editor_only(&window)?;
    let state = app.state::<AppState>();
    let Sent { id, draft, pressed } = receive(&state, &request)?;
    state.shelf().keep(id, draft, pressed)?;
    shelf_window::changed(&app);
    Ok(())
}

#[tauri::command]
pub fn close_editor(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    capture_id: Option<u64>,
    draft: Option<String>,
    keep: bool,
) -> Result<(), String> {
    editor_only(&window)?;
    if let Some(id) = capture_id {
        let mut shelf = state.shelf();
        // It may have been used, and then made way for another capture.
        if shelf.get(id).is_some() {
            shelf.mark(id, draft)?;
            shelf.close(id, keep, shelf::now());
        }
    }
    shelf_window::changed(&app);
    window.destroy().map_err(|e| e.to_string())
}

fn header<'a>(request: &'a Request<'_>, name: &str) -> Option<&'a str> {
    request.headers().get(name).and_then(|v| v.to_str().ok())
}

/// Marks and the picture made from them, as the editor sent them.
struct Sent {
    id: u64,
    draft: Option<String>,
    /// The picture, once checked against those marks.
    pressed: Result<Final, Refused>,
}

fn receive(state: &AppState, request: &Request<'_>) -> Result<Sent, String> {
    let id = header(request, "x-axio-capture")
        .and_then(|id| id.parse().ok())
        .ok_or("no capture was named")?;
    let InvokeBody::Raw(body) = request.body() else {
        return Err("expected a raw body".into());
    };
    let (draft, png) = unframe(body)?;
    let size = state.shelf().get(id).ok_or(shelf::GONE)?.original.size();
    // Decoding a large picture takes a while, so the shelf stays unlocked.
    let pressed = picture::press(png, size, draft.as_deref());
    Ok(Sent { id, draft, pressed })
}

/// Store the marks and their picture with the capture they belong to, and
/// answer with what may leave.
fn press(state: &AppState, request: &Request<'_>) -> Result<(u64, Final, Edition), String> {
    let Sent { id, draft, pressed } = receive(state, request)?;
    let mut shelf = state.shelf();
    let picture = shelf.finish(id, draft, pressed)?;
    let edition = shelf.get(id).ok_or(shelf::GONE)?.edition();
    Ok((id, picture, edition))
}

/// The marks and the picture made from them travel as one message, so they
/// cannot come from two different moments: a 32-bit big-endian length, that
/// many bytes of marks (none for an unmarked capture), then the PNG.
fn unframe(body: &[u8]) -> Result<(Option<String>, Vec<u8>), String> {
    let malformed = || "malformed picture".to_string();
    let (length, rest) = body.split_first_chunk::<4>().ok_or_else(malformed)?;
    let length = u32::from_be_bytes(*length) as usize;
    let (draft, png) = rest.split_at_checked(length).ok_or_else(malformed)?;
    if png.is_empty() {
        return Err("empty image".into());
    }
    let draft = match draft {
        [] => None,
        draft => Some(String::from_utf8(draft.to_vec()).map_err(|_| malformed())?),
    };
    Ok((draft, png.to_vec()))
}

#[derive(Serialize)]
pub struct ExportResult {
    pub action: String,
    /// What to show: the file, or the manifest of an attachment.
    pub path: Option<String>,
    /// The file that holds the picture.
    pub picture: Option<String>,
    pub close: bool,
}

/// A framed picture from the editor (see `unframe`); `x-axio-capture` names
/// the capture and `x-axio-action` selects `copy`, `save` (default folder, a
/// new name that never replaces a file), `save-as` (native dialog, which may
/// replace the file the user picks) or `handoff`. `reveal` needs no picture.
/// Async so the dialog and the disk never block the main thread.
#[tauri::command]
pub async fn export_png(
    app: AppHandle,
    window: WebviewWindow,
    request: Request<'_>,
) -> Result<ExportResult, String> {
    editor_only(&window)?;
    let state = app.state::<AppState>();
    let settings = state.settings();
    let action = header(&request, "x-axio-action")
        .unwrap_or("copy")
        .to_string();
    if action == "reveal" {
        let dir = export::save_dir(&settings);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        export::reveal(&dir).map_err(|e| format!("{e:#}"))?;
        return Ok(ExportResult {
            action,
            path: Some(dir.display().to_string()),
            picture: None,
            close: false,
        });
    }

    let (id, picture, edition) = press(&state, &request)?;
    let (path, file, close) = match action.as_str() {
        "copy" => {
            export::copy(&picture).map_err(|e| format!("{e:#}"))?;
            (None, None, settings.close_on_copy)
        }
        "save" => {
            let path = save(&picture, &settings)?;
            (Some(path.clone()), Some(path), settings.close_on_save)
        }
        "save-as" => match save_as(&app, &picture, &settings)? {
            Some(path) => (Some(path.clone()), Some(path), settings.close_on_save),
            None => {
                return Ok(ExportResult {
                    action: "cancelled".into(),
                    path: None,
                    picture: None,
                    close: false,
                });
            }
        },
        "handoff" => {
            let folder = export::save_dir(&settings).join("Attachments");
            let attachment =
                crate::handoff::export(&picture, &folder).map_err(|e| format!("{e:#}"))?;
            (
                Some(attachment.manifest.display().to_string()),
                Some(attachment.picture.display().to_string()),
                false,
            )
        }
        other => return Err(format!("unknown export action {other}")),
    };
    let left = file.clone().map_or(Export::Clipboard, Export::File);
    state.shelf().exported(id, edition, left, shelf::now());
    shelf_window::changed(&app);
    Ok(ExportResult {
        action,
        path,
        picture: file,
        close,
    })
}

/// Save under the next free name in the captures folder.
pub fn save(picture: &Final, settings: &Settings) -> Result<String, String> {
    let (width, height) = export::png_dimensions(picture.png());
    export::save_new(picture, settings, width, height)
        .map(|path| path.display().to_string())
        .map_err(|e| format!("{e:#}"))
}

/// `None` when the user cancels the dialog.
fn save_as(
    app: &AppHandle,
    picture: &Final,
    settings: &Settings,
) -> Result<Option<String>, String> {
    let (width, height) = export::png_dimensions(picture.png());
    // The user picks the name, so a pattern that no longer passes validation
    // only loses its suggestion.
    let suggested = export::new_capture_path(settings, width, height)
        .unwrap_or_else(|_| export::save_dir(settings).join("capture.png"));
    let directory = suggested
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| export::save_dir(settings));
    let file_name = suggested
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "capture.png".into());
    let _ = std::fs::create_dir_all(&directory);
    let chosen = app
        .dialog()
        .file()
        .add_filter("PNG image", &["png"])
        .set_directory(directory)
        .set_file_name(file_name)
        .blocking_save_file();
    let Some(chosen) = chosen else {
        return Ok(None);
    };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    export::save(picture, &path).map_err(|e| format!("{e:#}"))?;
    Ok(Some(path.display().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(draft: &[u8], png: &[u8]) -> Vec<u8> {
        let length = (draft.len() as u32).to_be_bytes();
        [&length[..], draft, png].concat()
    }

    #[test]
    fn the_marks_and_the_picture_come_out_as_they_went_in() {
        let marks = r#"{"text":"naïve ✓"}"#;
        assert_eq!(
            unframe(&frame(marks.as_bytes(), b"png")),
            Ok((Some(marks.into()), b"png".to_vec()))
        );
        assert_eq!(unframe(&frame(b"", b"png")), Ok((None, b"png".to_vec())));
    }

    /// Losing the marks would lose the covers that have to be checked.
    #[test]
    fn a_broken_message_is_never_taken_for_an_unmarked_picture() {
        for body in [
            &b""[..],
            b"\0\0\0",
            b"\0\0\0\x09marks",
            b"\xff\xff\xff\xffmarks",
            &frame(b"marks", b""),
            &frame(b"\xff\xfe", b"png"),
        ] {
            assert!(unframe(body).is_err(), "{body:?}");
        }
    }

    fn taken(state: &AppState) -> (u64, image::RgbaImage) {
        let cropped = image::RgbaImage::new(2, 2);
        let png = capture::encode_png(&cropped).unwrap();
        (state.shelf().add(png, shelf::now()), cropped)
    }

    #[test]
    fn an_unmarked_capture_that_cannot_be_saved_stays_on_the_shelf_as_work() {
        let state = AppState::default();
        let (id, cropped) = taken(&state);
        let settings = Settings {
            file_pattern: "../outside".into(),
            ..Settings::default()
        };
        let delivery = deliver(
            &state,
            id,
            None,
            Some(&|| save_unmarked(&cropped, &settings)),
        );
        assert!(delivery.problem().is_some());
        state.shelf().close(id, true, shelf::now());
        assert!(state.held_capture().is_some());
    }

    /// The steps are stand-ins: nothing here touches the clipboard or a disk.
    #[test]
    fn copying_and_saving_is_done_only_when_both_are() {
        let (busy, full) = (|| Err("busy".to_string()), || Err("disk full".to_string()));
        let saved = || Ok("/one.png".to_string());
        type Case = (
            Result<(), String>,
            Result<String, String>,
            &'static str,
            &'static str,
        );
        let cases: [Case; 3] = [
            (Ok(()), full(), "not saved", "copied to the clipboard"),
            (busy(), saved(), "not copied", "saved to /one.png"),
            (busy(), full(), "not copied or saved", ""),
        ];
        for (copied, saved, title, done) in cases {
            let state = AppState::default();
            let (id, _) = taken(&state);
            let delivery = deliver(
                &state,
                id,
                Some(&|_| copied.clone()),
                Some(&|| saved.clone()),
            );
            state.shelf().close(id, true, shelf::now());
            assert!(state.held_capture().is_some(), "{title}: quitting warns");
            assert!(!state.shelf().get(id).unwrap().used(), "{title}");

            let problem = delivery.problem().unwrap();
            assert_eq!(problem.0, format!("The capture was {title}"));
            assert!(problem.1.contains(done), "{}", problem.1);
            for error in [copied.err(), saved.clone().err()].into_iter().flatten() {
                assert!(problem.1.contains(&error), "{}", problem.1);
            }
            // What did leave is remembered, for a cover added later.
            let shelf = state.shelf();
            let exports = &shelf.get(id).unwrap().exports;
            assert_eq!(exports.clipboard, title == "not saved");
            assert_eq!(exports.files.len(), usize::from(title == "not copied"));
        }
    }

    #[test]
    fn a_capture_that_was_copied_and_saved_is_done() {
        let state = AppState::default();
        let (id, _) = taken(&state);
        let save = || Ok("/captures/one.png".to_string());
        let delivery = deliver(&state, id, Some(&|_| Ok(())), Some(&save));
        assert_eq!(delivery.problem(), None);
        assert_eq!(
            delivery.done,
            ["copied to the clipboard", "saved to /captures/one.png"]
        );
        state.shelf().close(id, true, shelf::now());
        assert_eq!(state.held_capture(), None);
    }
}

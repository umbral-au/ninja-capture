use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager};

use crate::{ending, export, overlay, shelf_window, start};

/// The Mac menu bar with a Quit that asks first. The predefined one ends the
/// process at once. Its event reaches the handler below, like the tray's.
#[cfg(target_os = "macos")]
pub fn app_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::default(app)?;
    if let Some(tauri::menu::MenuItemKind::Submenu(own)) = menu.items()?.first() {
        let quit = own.items()?.len().saturating_sub(1);
        own.remove_at(quit)?;
        own.append(&MenuItem::with_id(
            app,
            "quit",
            "Quit Axio Capture",
            true,
            Some("CmdOrCtrl+Q"),
        )?)?;
    }
    Ok(menu)
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let shortcut = start::working_shortcut(app);
    let capture = MenuItem::with_id(app, "capture", "Capture region", true, shortcut)?;
    let editor = MenuItem::with_id(app, "editor", "Open editor", true, None::<&str>)?;
    let shelf = MenuItem::with_id(app, "shelf", "Open shelf", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let updates = MenuItem::with_id(app, "updates", "Check for updates…", true, None::<&str>)?;
    let folder = MenuItem::with_id(app, "folder", "Open captures folder", true, None::<&str>)?;
    let licences = MenuItem::with_id(app, "licences", "Open-source licences", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Axio Capture", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &capture,
            &editor,
            &shelf,
            &PredefinedMenuItem::separator(app)?,
            &settings,
            &folder,
            &updates,
            &licences,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Axio Capture")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "capture" => overlay::begin_capture(app.clone()),
            "editor" => {
                let state = app.state::<crate::state::AppState>();
                let empty = state.shelf().current().is_none();
                if empty {
                    overlay::begin_capture(app.clone());
                } else {
                    overlay::show_editor(app);
                }
            }
            "shelf" => shelf_window::show(app),
            "settings" => overlay::show_settings(app),
            "updates" => crate::updater::check_now(app.clone()),
            "folder" => {
                let dir = export::save_dir(&app.state::<crate::state::AppState>().settings());
                let _ = std::fs::create_dir_all(&dir);
                if let Err(error) = export::reveal(&dir) {
                    eprintln!("axio-capture: open folder: {error:#}");
                }
            }
            "licences" => {
                let opened = app
                    .path()
                    .resource_dir()
                    .map_err(anyhow::Error::from)
                    .and_then(|dir| export::reveal(&dir.join(export::NOTICES)));
                if let Err(error) = opened {
                    eprintln!("axio-capture: open licences: {error:#}");
                }
            }
            "quit" => ending::quit(app),
            _ => {}
        });

    #[cfg(target_os = "macos")]
    {
        // Menu-bar icons are monochrome templates that macOS tints itself.
        let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray/128x128.png"))?;
        builder = builder.icon(icon).icon_as_template(true);
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(icon) = app.default_window_icon().cloned() {
            builder = builder.icon(icon);
        }
    }

    builder.build(app)?;
    Ok(())
}

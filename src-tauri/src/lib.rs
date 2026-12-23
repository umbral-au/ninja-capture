//! Axio Capture: region screenshots with an annotation editor.
//!
//! Rust owns every screen pixel and every side effect (capture, windows,
//! clipboard, files, hotkeys). The two web pages only draw: the overlay draws
//! the frozen screen and a selection rectangle, the editor draws the crop and
//! the annotations on top of it.

mod capture;
mod cli;
mod commands;
mod discard;
mod disk;
mod ending;
mod export;
mod handoff;
mod hotkey;
mod install;
mod naming;
mod overlay;
mod permission;
mod selection;
mod settings;
mod start;
mod state;
mod tray;
mod updater;

use tauri::Manager;

/// The default hotkey. `Cmd+Shift+3/4/5` belong to macOS and `PrintScreen`
/// does not exist on Mac keyboards; `2` sits in that row, is unassigned by the
/// system and by common apps, and crosses to Windows and Linux as
/// `Ctrl+Shift+2` with the same string.
pub const CAPTURE_SHORTCUT: &str = "CmdOrCtrl+Shift+2";

/// `macos_launcher` exists only on macOS builds of the plugin.
fn autostart_plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let builder = tauri_plugin_autostart::Builder::new();
    #[cfg(target_os = "macos")]
    let builder = builder.macos_launcher(tauri_plugin_autostart::MacosLauncher::LaunchAgent);
    builder.build()
}

/// Returns nothing on purpose. Tauri ends the app when setup returns an error,
/// and in 0.1.1 a shortcut that another program held did that without a word.
fn set_up(app: &mut tauri::App) {
    let handle = app.handle().clone();
    let first_start = settings::is_first_start(&handle);
    let loaded = settings::load(&handle);
    let problem = start::shortcut(&loaded.shortcut, |shortcut| {
        hotkey::register(&handle, shortcut)
    });
    // The initial policy must be set on `App` before the loop runs:
    // tao applies it in applicationDidFinishLaunching, after this.
    #[cfg(target_os = "macos")]
    app.set_activation_policy(settings::initial_activation_policy(&loaded));
    settings::apply_system(&handle, &loaded);
    *app.state::<state::AppState>()
        .settings
        .lock()
        .expect("settings lock") = loaded;
    // Without its icon the app would run with nothing to see.
    let tray =
        tray::install(&handle).inspect_err(|error| eprintln!("axio-capture: tray icon: {error}"));
    let acted = cli::handle(&handle, std::env::args().skip(1), None, false);
    let startup = handle.clone();
    std::thread::spawn(move || {
        install::offer_move_to_applications(&startup);
        if (first_start || tray.is_err()) && !acted {
            start::welcome(&startup);
        }
        if let Some(problem) = problem {
            start::explain(&startup, problem);
        }
        updater::schedule(startup);
    });
}

pub fn run() {
    permission::answer_probe();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            // A second launch forwards its arguments here; with none it is a
            // capture request.
            cli::handle(app, args.into_iter().skip(1), Some(cwd.as_ref()), true);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(autostart_plugin())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(state::AppState::default())
        .setup(|app| {
            set_up(app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::start_capture,
            commands::overlay_image,
            commands::overlay_show,
            commands::overlay_cancel,
            commands::overlay_confirm,
            commands::editor_draft,
            commands::editor_image,
            commands::close_editor,
            commands::export_png,
            commands::app_info,
            commands::get_settings,
            commands::set_settings,
            commands::pick_save_dir,
            commands::preview_file_name,
            commands::naming_tokens,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Axio Capture")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
                // Closing the last window must not quit a tray application;
                // only an explicit exit (tray Quit, updater restart) carries a code.
                if code.is_none() {
                    api.prevent_exit();
                }
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = &event {
                // Without a capture the editor says how to take one, which is
                // what someone who cannot find the menu bar icon needs.
                if !app.state::<state::AppState>().selection.active() {
                    overlay::show_editor(app);
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = app;
        });
}

#[cfg(test)]
mod tests {
    /// Does not compile once setup can fail again.
    #[test]
    fn nothing_that_goes_wrong_in_setup_can_end_the_app() {
        let _: fn(&mut tauri::App) = super::set_up;
    }
}

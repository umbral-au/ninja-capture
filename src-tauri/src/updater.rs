//! In-app updates from the GitHub release feed declared in `tauri.conf.json`.
//! Every artifact is verified against the public key embedded there before it
//! is installed; the private key never leaves the release workflow.

use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_updater::UpdaterExt;

use crate::discard::{self, Outcome, Prompt, Stage};
use crate::ending::{self, Blocker, Installed, Task};
use crate::state::AppState;

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);
const RECHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const DOWNLOAD_PAGE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");

/// Background checks: a first one shortly after launch, then every six hours.
/// Quiet unless there is an update to install or to restart for. Debug builds
/// never check on their own.
pub fn schedule(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        // After a move the user kept open, asking again at once would nag.
        std::thread::sleep(match state.endings.installed() {
            Some(_) => RECHECK_EVERY,
            None => FIRST_CHECK_DELAY,
        });
        loop {
            if state.settings().check_updates {
                run(&app, false);
            }
            std::thread::sleep(RECHECK_EVERY);
        }
    });
}

/// The tray's "Check for updates…": always reports an outcome.
pub fn check_now(app: AppHandle) {
    std::thread::spawn(move || run(&app, true));
}

fn run(app: &AppHandle, interactive: bool) {
    let state = app.state::<AppState>();
    if let Some(blocker) = state.endings.blocker() {
        if interactive || matches!(blocker, Blocker::Installed(_)) {
            ending::explain(app, blocker);
        }
        return;
    }
    let found = tauri::async_runtime::block_on(find(app));
    state.selection.wait();
    match found {
        Ok(Some(update)) if crate::install::can_update_in_place() => offer(app, update),
        Ok(Some(update)) => explain_reinstall(app, &update),
        Ok(None) => {
            if interactive {
                app.dialog()
                    .message(format!(
                        "Axio Capture {} is the latest version.",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .title("Up to date")
                    .blocking_show();
            }
        }
        Err(error) => {
            eprintln!("axio-capture: update check: {error}");
            if interactive {
                app.dialog()
                    .message(format!("Could not check for updates.\n\n{error}"))
                    .title("Update check failed")
                    .kind(MessageDialogKind::Error)
                    .blocking_show();
            }
        }
    }
}

async fn find(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| e.to_string())
}

fn offer(app: &AppHandle, update: tauri_plugin_updater::Update) {
    let notes = update
        .body
        .as_deref()
        .map(str::trim)
        .filter(|body| !body.is_empty())
        .map(|body| format!("\n\n{body}"))
        .unwrap_or_default();
    let install = app
        .dialog()
        .message(format!(
            "Version {} is available; you have {}.{notes}",
            update.version, update.current_version
        ))
        .title("Update available")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Update and restart".into(),
            "Later".into(),
        ))
        .blocking_show();
    if !install {
        return;
    }

    let state = app.state::<AppState>();
    let claim = match state.endings.claim(Task::Update) {
        Ok(claim) => claim,
        Err(blocker) => return ending::explain(app, blocker),
    };
    let result = ending::install(
        &state,
        claim,
        || tauri::async_runtime::block_on(update.download(|_, _| {}, || {})),
        |stage| discard::ask(app, discard_prompt(stage, &update.version)),
        |bytes| {
            update.install(bytes)?;
            Ok(installed(&update.version))
        },
    );
    match result {
        Ok(Outcome::Finished) => ending::finish(app),
        Ok(Outcome::Declined | Outcome::Kept) => {}
        Err(error) => {
            eprintln!("axio-capture: update install: {error}");
            state.selection.wait();
            app.dialog()
                .message(format!("The update could not be installed.\n\n{error}"))
                .title("Update failed")
                .kind(MessageDialogKind::Error)
                .blocking_show();
        }
    }
}

fn installed(version: &str) -> Installed {
    Installed::Update {
        version: version.into(),
    }
}

fn discard_prompt(stage: Stage, version: &str) -> Prompt {
    match stage {
        Stage::Before => Prompt {
            title: "Save your capture before updating?",
            message: format!(
                "Version {version} is ready to install. Installing it restarts Axio Capture and \
                 discards your current capture and its annotations, which are kept only in \
                 memory.\n\n\
                 Choose Later to copy or save the capture first, then choose Check for updates… \
                 in the Axio Capture menu. If you have already done that, discard it and update."
            ),
            proceed: "Discard and update",
        },
        Stage::After => installed(version).discard_prompt(),
    }
}

/// macOS runs this copy from a read-only mount, so installing would fail. The
/// way out is a reinstall in Finder; clearing the quarantine flag from here
/// would bypass a Gatekeeper decision that is the user's to make.
fn explain_reinstall(app: &AppHandle, update: &tauri_plugin_updater::Update) {
    let open = app
        .dialog()
        .message(reinstall_guidance(
            &update.version,
            &update.current_version,
            discard::held(app).is_some(),
        ))
        .title("Update available")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Open download page".into(),
            "Later".into(),
        ))
        .blocking_show();
    if open {
        let _ = std::process::Command::new("open")
            .arg(DOWNLOAD_PAGE)
            .spawn();
    }
}

fn reinstall_guidance(version: &str, current: &str, holds_capture: bool) -> String {
    let draft = if holds_capture {
        discard::SAVE_FIRST
    } else {
        ""
    };
    format!(
        "Version {version} is available; you have {current}.\n\n\
         This copy cannot update itself. macOS is running it from a temporary read-only \
         location, as it does with a downloaded app that was not moved in Finder.{draft}\n\n\
         To update, download the new disk image and quit Axio Capture. Open the image in \
         Finder and drag Axio Capture to the Applications folder, replacing the copy there."
    )
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::state::Capture;

    fn take_capture(state: &AppState) {
        *state.capture.lock().unwrap() = Some(Capture::new(vec![1]));
    }

    /// `offer` once the user accepted, with the network and the bundle faked.
    fn update<T>(
        state: &AppState,
        download: impl FnOnce() -> Result<T, String>,
        ask: impl Fn(Stage) -> bool,
        install: impl FnOnce(T) -> Result<(), String>,
    ) -> Result<Outcome, String> {
        let claim = state.endings.claim(Task::Update).unwrap();
        ending::install(state, claim, download, ask, |update| {
            install(update)?;
            Ok(installed("0.3.0"))
        })
    }

    #[test]
    fn a_capture_taken_during_the_download_is_kept_and_nothing_is_installed() {
        let state = AppState::default();
        let asked = Cell::new(0);
        let outcome = update(
            &state,
            || {
                take_capture(&state);
                Ok("update")
            },
            |stage| {
                assert_eq!(stage, Stage::Before);
                asked.set(asked.get() + 1);
                false
            },
            |_| panic!("the user chose Later"),
        );
        assert_eq!(outcome, Ok(Outcome::Declined));
        assert_eq!(asked.get(), 1);
        assert!(state.held_capture().is_some());
    }

    #[test]
    fn an_update_without_a_capture_installs_without_another_prompt() {
        let state = AppState::default();
        let installed = Cell::new(None);
        let outcome = update(
            &state,
            || Ok("update"),
            |_| panic!("nothing to lose"),
            |update| {
                installed.set(Some(update));
                Ok(())
            },
        );
        assert_eq!(outcome, Ok(Outcome::Finished));
        assert_eq!(installed.get(), Some("update"));
    }

    #[test]
    fn a_failed_download_neither_asks_nor_installs() {
        let state = AppState::default();
        take_capture(&state);
        let outcome = update(
            &state,
            || Err::<(), _>("bad signature".into()),
            |_| panic!("there is nothing to install"),
            |()| panic!("there is nothing to install"),
        );
        assert_eq!(outcome, Err("bad signature".into()));
    }

    #[test]
    fn a_selection_begun_during_the_download_is_finished_before_installing() {
        let state = AppState::default();
        std::thread::scope(|scope| {
            let outcome = update(
                &state,
                || {
                    assert!(state.selection.begin());
                    scope.spawn(|| {
                        std::thread::sleep(Duration::from_millis(100));
                        take_capture(&state);
                        state.selection.end();
                    });
                    Ok(())
                },
                |stage| {
                    assert_eq!(stage, Stage::Before);
                    false
                },
                |()| panic!("the user chose Later"),
            );
            assert_eq!(outcome, Ok(Outcome::Declined));
        });
        assert!(state.held_capture().is_some());
    }

    /// Installing can wait on an administrator password, and does not end the
    /// process on macOS or Linux. An image can still be opened meanwhile.
    #[test]
    fn a_capture_opened_while_installing_holds_off_the_restart() {
        let state = AppState::default();
        let outcome = update(
            &state,
            || Ok(()),
            |stage| {
                assert_eq!(stage, Stage::After);
                false
            },
            |()| {
                take_capture(&state);
                Ok(())
            },
        );
        assert_eq!(outcome, Ok(Outcome::Kept));
        assert_eq!(
            state.endings.blocker(),
            Some(Blocker::Installed(installed("0.3.0"))),
            "the next check offers the restart, not the update"
        );
    }

    #[test]
    fn the_warning_says_what_is_lost_and_how_to_keep_it() {
        for stage in [Stage::Before, Stage::After] {
            let prompt = discard_prompt(stage, "0.3.0");
            for part in ["Version 0.3.0", "discards", "Choose Later to copy or save"] {
                assert!(prompt.message.contains(part), "{part}: {}", prompt.message);
            }
        }
    }

    #[test]
    fn reinstall_advice_says_to_save_an_open_capture_before_quitting() {
        assert!(!reinstall_guidance("0.3.0", "0.2.1", false).contains("only in memory"));
        let message = reinstall_guidance("0.3.0", "0.2.1", true);
        let save = message.find("First copy or save the capture").unwrap();
        assert!(
            save < message.find("quit Axio Capture").unwrap(),
            "{message}"
        );
    }

    #[test]
    fn a_copy_that_cannot_update_is_pointed_to_finder() {
        let message = reinstall_guidance("0.3.0", "0.2.1", false);
        assert!(message.starts_with("Version 0.3.0 is available; you have 0.2.1."));
        for part in ["quit Axio Capture", "in Finder", "Applications"] {
            assert!(message.contains(part), "{part}: {message}");
        }
    }
}

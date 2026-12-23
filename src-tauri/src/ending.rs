//! An update, a move and a relaunch each end this process, so only one runs
//! at a time. Two at once could install twice, copy a bundle that is being
//! replaced, or restart halfway through either.

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

use crate::discard::{self, Outcome, Prompt, Stage};
use crate::overlay;
use crate::shelf::AT_RISK;
use crate::state::AppState;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    Update,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Move,
    Relaunch,
    Quit,
}

/// Work that is done and takes effect once this process is replaced.
#[derive(Clone, Debug, PartialEq)]
pub enum Installed {
    Update {
        version: String,
    },
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Move {
        to: PathBuf,
    },
}

/// Why a task cannot start.
#[derive(Debug, PartialEq)]
pub enum Blocker {
    Running(Task),
    Installed(Installed),
}

#[derive(Default)]
struct Progress {
    running: Option<Task>,
    installed: Option<Installed>,
}

impl Progress {
    fn blocker(&self, task: Task) -> Option<Blocker> {
        if let Some(running) = self.running {
            return Some(Blocker::Running(running));
        }
        // Ending the process is what the installed copy is waiting for.
        match task {
            Task::Update | Task::Move => self.installed.clone().map(Blocker::Installed),
            Task::Relaunch | Task::Quit => None,
        }
    }
}

#[derive(Default)]
pub struct Endings(Mutex<Progress>);

impl Endings {
    /// What would keep an update or a move from starting.
    pub fn blocker(&self) -> Option<Blocker> {
        self.progress().blocker(Task::Update)
    }

    /// Never waits: a capture that finds the permission granted claims the
    /// relaunch while an update may be waiting for that capture to end.
    pub fn claim(&self, task: Task) -> Result<Claim<'_>, Blocker> {
        let mut progress = self.progress();
        if let Some(blocker) = progress.blocker(task) {
            return Err(blocker);
        }
        progress.running = Some(task);
        Ok(Claim(self))
    }

    pub fn installed(&self) -> Option<Installed> {
        self.progress().installed.clone()
    }

    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.0.lock().expect("endings lock")
    }
}

/// The right to end this process, given back when dropped.
pub struct Claim<'a>(&'a Endings);

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.0.progress().running = None;
    }
}

/// Prepare, install, and tell whether this process may end now. The caller
/// ends it on `Finished`, so nothing else is allowed to start after that.
pub fn install<T, E>(
    state: &AppState,
    claim: Claim<'_>,
    prepare: impl FnOnce() -> Result<T, E>,
    ask: impl Fn(Stage) -> bool,
    install: impl FnOnce(T) -> Result<Installed, E>,
) -> Result<Outcome, E> {
    // Preparing an update can take minutes in which the user takes a capture,
    // so look for one only afterwards.
    let prepared = prepare()?;
    let outcome = discard::guard(state, ask, || {
        let installed = install(prepared)?;
        claim.0.progress().installed = Some(installed);
        Ok(())
    })?;
    if outcome == Outcome::Finished {
        std::mem::forget(claim);
    }
    Ok(outcome)
}

/// End this process and start the copy that should run next.
pub fn finish(app: &AppHandle) {
    match app.state::<AppState>().endings.installed() {
        Some(Installed::Move { to }) => {
            // Launch the moved copy after this one has exited, or the
            // single-instance guard would hand the launch straight back to us.
            let _ = std::process::Command::new("sh")
                .args(["-c", "sleep 1; open \"$0\""])
                .arg(to)
                .spawn();
            app.exit(0);
        }
        Some(Installed::Update { .. }) | None => app.restart(),
    }
}

/// Quit from a menu. Never waits, not even for a selection: whatever else is
/// stuck, this has to be able to end the app.
pub fn quit(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        if state.selection.active() {
            // Its overlays would cover the question.
            overlay::cancel(&app);
        }
        if confirm_quit(&state, |prompt| discard::ask(&app, prompt)) {
            app.exit(0);
        }
    });
}

fn confirm_quit(state: &AppState, ask: impl Fn(Prompt) -> bool) -> bool {
    let claim = state.endings.claim(Task::Quit);
    let running = match &claim {
        // The question is already up.
        Err(Blocker::Running(Task::Quit)) => return false,
        Err(Blocker::Running(task)) => Some(*task),
        Err(Blocker::Installed(_)) | Ok(_) => None,
    };
    let confirmed = loop {
        let holds_capture = state.held_capture().is_some();
        let Some(prompt) = quit_prompt(running, holds_capture) else {
            break true;
        };
        if !ask(prompt) {
            break false;
        }
        // One may have come while a question that did not mention it was open.
        if holds_capture || state.held_capture().is_none() {
            break true;
        }
    };
    if confirmed {
        std::mem::forget(claim);
    }
    confirmed
}

/// What quitting now would cost, if anything.
fn quit_prompt(running: Option<Task>, holds_capture: bool) -> Option<Prompt> {
    let busy = match running {
        Some(Task::Update) => Some(
            "An update is still in progress. Quitting now can interrupt it and leave Axio Capture \
             unable to open.",
        ),
        Some(Task::Move) => Some(
            "Axio Capture is still moving to the Applications folder. Quitting now can interrupt \
             that.",
        ),
        Some(Task::Relaunch | Task::Quit) | None => None,
    };
    let loses = holds_capture.then(|| {
        format!(
            "Quitting discards the captures on your shelf and their annotations. They are kept \
             only in memory, and {AT_RISK}"
        )
    });
    let (title, proceed) = match (busy, &loses) {
        (None, None) => return None,
        (Some(_), None) => ("Quit during an installation?", "Quit anyway"),
        (_, Some(_)) => ("Save your captures before quitting?", "Discard and quit"),
    };
    let message = [
        busy,
        loses.as_deref(),
        holds_capture.then_some("Choose Later to copy or save what you need first."),
    ];
    Some(Prompt {
        title,
        message: message
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n\n"),
        proceed,
    })
}

/// Tell the user why a task did not start and, when only the restart is left,
/// offer that instead. Blocks, so never on the main thread.
pub fn explain(app: &AppHandle, blocker: Blocker) {
    match blocker {
        Blocker::Running(task) => {
            app.dialog()
                .message(busy(task))
                .title("Axio Capture is busy")
                .blocking_show();
        }
        Blocker::Installed(installed) => {
            let question = || {
                let (title, message, restart) = installed.question();
                app.dialog()
                    .message(message)
                    .title(title)
                    .buttons(MessageDialogButtons::OkCancelCustom(
                        restart.into(),
                        "Later".into(),
                    ))
                    .blocking_show()
            };
            let warning = || discard::ask(app, installed.discard_prompt());
            if confirm_restart(&app.state::<AppState>(), question, warning) {
                finish(app);
            }
        }
    }
}

pub fn busy(task: Task) -> String {
    let what = match task {
        Task::Update => "An update is already in progress.",
        Task::Move => "A move to the Applications folder is already in progress.",
        Task::Relaunch => "A relaunch is already waiting for your answer.",
        Task::Quit => "Axio Capture has asked whether to quit.",
    };
    format!("{what} Answer any question Axio Capture has open or let it finish, then try again.")
}

/// Whether to restart into what is already installed. One question is enough:
/// the warning about an open capture, or else a plain one.
fn confirm_restart(
    state: &AppState,
    question: impl FnOnce() -> bool,
    warning: impl Fn() -> bool,
) -> bool {
    let Ok(claim) = state.endings.claim(Task::Relaunch) else {
        return false;
    };
    state.selection.wait();
    if state.held_capture().is_none() && !question() {
        return false;
    }
    let confirmed =
        discard::guard(state, |_| warning(), || Ok::<_, Infallible>(())) == Ok(Outcome::Finished);
    if confirmed {
        std::mem::forget(claim);
    }
    confirmed
}

impl Installed {
    fn question(&self) -> (&'static str, String, &'static str) {
        match self {
            Self::Update { version } => (
                "Restart to finish updating?",
                format!("Version {version} is installed. Restart Axio Capture to use it."),
                "Restart now",
            ),
            Self::Move { .. } => (
                "Relaunch from Applications?",
                "Axio Capture is now in the Applications folder, but the copy that is running is \
                 the old one. Relaunch to use the new one."
                    .into(),
                "Relaunch now",
            ),
        }
    }

    pub fn discard_prompt(&self) -> Prompt {
        match self {
            Self::Update { version } => Prompt {
                title: "Save your captures before restarting?",
                message: format!(
                    "Version {version} is installed and opens the next time Axio Capture starts. \
                     Restarting now discards the captures on your shelf and their annotations. \
                     They are kept only in memory, and {AT_RISK}\n\n\
                     Choose Later to copy or save what you need first, then choose Check for \
                     updates… in the Axio Capture menu to restart."
                ),
                proceed: "Discard and restart",
            },
            Self::Move { .. } => Prompt {
                title: "Save your captures before relaunching?",
                message: "Axio Capture is now in the Applications folder. Relaunching from there \
                          discards the captures on your shelf and their annotations. They are \
                          kept only in memory, and at least one is pinned or has not been copied \
                          or saved.\n\n\
                          Choose Later to copy or save what you need first, then choose Check for \
                          updates… in the Axio Capture menu to relaunch."
                    .into(),
                proceed: "Discard and relaunch",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;

    const TASKS: [Task; 4] = [Task::Update, Task::Move, Task::Relaunch, Task::Quit];

    fn take_capture(state: &AppState) {
        state.take_capture();
    }

    fn update() -> Installed {
        Installed::Update {
            version: "0.3.0".into(),
        }
    }

    fn moved() -> Installed {
        Installed::Move {
            to: "/Applications/Axio Capture.app".into(),
        }
    }

    fn refused(state: &AppState, task: Task) -> Option<Blocker> {
        state.endings.claim(task).err()
    }

    /// Keep a capture that arrives during the install, so it stays unfinished.
    fn install_and_keep(state: &AppState, task: Task, installed: Installed) {
        let claim = state.endings.claim(task).unwrap();
        let outcome = install(
            state,
            claim,
            || Ok::<_, String>(()),
            |_| false,
            |()| {
                take_capture(state);
                Ok(installed)
            },
        );
        assert_eq!(outcome, Ok(Outcome::Kept));
    }

    #[test]
    fn nothing_else_starts_while_one_task_is_running() {
        for running in TASKS {
            let state = AppState::default();
            let claim = state.endings.claim(running).unwrap();
            for task in TASKS {
                assert_eq!(
                    refused(&state, task),
                    Some(Blocker::Running(running)),
                    "{task:?} during {running:?}"
                );
            }
            drop(claim);
            for task in TASKS {
                assert_eq!(refused(&state, task), None, "{task:?} after {running:?}");
            }
        }
    }

    #[test]
    fn an_overlapping_attempt_is_refused_in_every_phase_of_an_install() {
        let state = AppState::default();
        take_capture(&state);
        let checked = Cell::new(0);
        let check = || {
            for task in TASKS {
                assert_eq!(refused(&state, task), Some(Blocker::Running(Task::Update)));
            }
            checked.set(checked.get() + 1);
        };
        let claim = state.endings.claim(Task::Update).unwrap();
        let outcome = install(
            &state,
            claim,
            || {
                check();
                Ok::<_, String>(())
            },
            |_| {
                check();
                true
            },
            |()| {
                check();
                Ok(update())
            },
        );
        assert_eq!(outcome, Ok(Outcome::Finished));
        assert_eq!(checked.get(), 3);
        // The process is about to end, and nothing may slip in before it does.
        check();
        assert!(!state.selection.begin());
    }

    #[test]
    fn a_task_can_be_retried_after_it_was_cancelled_or_failed() {
        let state = AppState::default();
        take_capture(&state);
        let attempt = |prepared: Result<(), &'static str>, agree, installed| {
            let claim = state.endings.claim(Task::Update).unwrap();
            install(&state, claim, || prepared, |_| agree, |()| installed)
        };

        let outcome = attempt(Err("no network"), true, Ok(update()));
        assert_eq!(outcome, Err("no network"));
        let outcome = attempt(Ok(()), false, Ok(update()));
        assert_eq!(outcome, Ok(Outcome::Declined));
        let outcome = attempt(Ok(()), true, Err("no space"));
        assert_eq!(outcome, Err("no space"));

        assert_eq!(state.endings.blocker(), None);
        assert!(state.selection.begin(), "captures work again");
        state.selection.end();
        let outcome = attempt(Ok(()), true, Ok(update()));
        assert_eq!(outcome, Ok(Outcome::Finished));
    }

    #[test]
    fn a_panic_gives_the_claim_and_the_screen_back() {
        let state = AppState::default();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let claim = state.endings.claim(Task::Move).unwrap();
            install(
                &state,
                claim,
                || Ok::<_, String>(()),
                |_| true,
                |()| panic!("ditto"),
            )
        }));
        assert!(result.is_err());
        assert_eq!(state.endings.blocker(), None);
        assert!(state.selection.begin());
    }

    #[test]
    fn an_installed_copy_kept_for_later_is_not_installed_again() {
        for (task, installed) in [(Task::Update, update()), (Task::Move, moved())] {
            let state = AppState::default();
            install_and_keep(&state, task, installed.clone());
            assert_eq!(
                state.endings.blocker(),
                Some(Blocker::Installed(installed.clone()))
            );
            for task in [Task::Update, Task::Move] {
                assert_eq!(
                    refused(&state, task),
                    Some(Blocker::Installed(installed.clone()))
                );
            }
            // The permission relaunch may still go ahead, and finishes it.
            assert_eq!(refused(&state, Task::Relaunch), None);
        }
    }

    #[test]
    fn the_restart_can_be_offered_again_after_later() {
        let state = AppState::default();
        install_and_keep(&state, Task::Update, update());
        let plain = || panic!("the warning asks instead");

        assert!(!confirm_restart(&state, plain, || false));
        assert_eq!(
            state.endings.blocker(),
            Some(Blocker::Installed(update())),
            "still waiting for a restart"
        );
        assert!(state.selection.begin(), "captures work again");
        state.selection.end();

        assert!(confirm_restart(&state, plain, || true));
        assert_eq!(
            refused(&state, Task::Relaunch),
            Some(Blocker::Running(Task::Relaunch))
        );
    }

    #[test]
    fn a_restart_without_an_open_capture_asks_once_and_plainly() {
        let no_warning = || panic!("nothing to lose");
        let state = AppState::default();
        assert!(!confirm_restart(&state, || false, no_warning));
        assert!(confirm_restart(&state, || true, no_warning));
    }

    #[test]
    fn a_capture_taken_behind_the_plain_restart_question_gets_the_warning() {
        let state = AppState::default();
        let question = || {
            take_capture(&state);
            true
        };
        let warned = Cell::new(false);
        let warning = || {
            warned.set(true);
            false
        };
        assert!(!confirm_restart(&state, question, warning));
        assert!(warned.get());
    }

    #[test]
    fn quitting_with_nothing_to_lose_does_not_ask() {
        let state = AppState::default();
        assert!(confirm_quit(&state, |_| panic!("nothing to lose")));

        let state = AppState::default();
        state.take_capture();
        let (id, edition) = {
            let shelf = state.shelf();
            let item = shelf.current().unwrap();
            (item.id, item.edition())
        };
        state
            .shelf()
            .exported(id, edition, crate::shelf::Export::Clipboard, 0);
        assert!(confirm_quit(&state, |_| panic!("it was copied")));
    }

    #[test]
    fn quitting_with_unused_work_asks_and_can_be_called_off() {
        let state = AppState::default();
        state.take_capture();
        let answer = |agree: bool| {
            confirm_quit(&state, |prompt| {
                assert!(prompt.message.contains("Quitting discards the captures"));
                assert!(prompt.message.contains("Choose Later to copy or save"));
                assert!(
                    !confirm_quit(&state, |_| panic!("already asking")),
                    "one question at a time"
                );
                agree
            })
        };
        assert!(!answer(false));
        assert_eq!(refused(&state, Task::Update), None, "updates work again");
        assert!(answer(true));
        assert_eq!(
            refused(&state, Task::Update),
            Some(Blocker::Running(Task::Quit))
        );
    }

    #[test]
    fn quitting_warns_about_an_installation_but_never_traps_the_user() {
        for task in [Task::Update, Task::Move] {
            let state = AppState::default();
            let claim = state.endings.claim(task).unwrap();
            let ask = |agree: bool| {
                confirm_quit(&state, |prompt| {
                    assert!(prompt.message.contains("Quitting now can interrupt"));
                    assert!(!prompt.message.contains("shelf"));
                    agree
                })
            };
            assert!(!ask(false));
            assert!(ask(true));
            drop(claim);
        }
        let state = AppState::default();
        state.take_capture();
        let _claim = state.endings.claim(Task::Update).unwrap();
        confirm_quit(&state, |prompt| {
            assert!(prompt.message.contains("update is still in progress"));
            assert!(prompt.message.contains("discards the captures"));
            false
        });
    }

    /// The first question was only about the update, so its answer gives up no
    /// capture.
    #[test]
    fn quitting_asks_about_a_capture_that_came_during_another_question() {
        let state = AppState::default();
        let _claim = state.endings.claim(Task::Update).unwrap();
        let asked = Cell::new(0);
        let confirmed = confirm_quit(&state, |prompt| {
            asked.set(asked.get() + 1);
            assert_eq!(prompt.message.contains("shelf"), asked.get() == 2);
            if asked.get() == 1 {
                take_capture(&state);
            }
            asked.get() == 1
        });
        assert!(!confirmed);
        assert_eq!(asked.get(), 2);
    }

    /// An overlay that never appears leaves its selection open for good.
    #[test]
    fn quitting_does_not_wait_for_a_selection() {
        let state = AppState::default();
        assert!(state.selection.begin());
        assert!(confirm_quit(&state, |_| panic!("nothing to lose")));
    }

    #[test]
    fn a_second_restart_prompt_is_not_stacked_on_the_first() {
        let state = AppState::default();
        let claim = state.endings.claim(Task::Relaunch).unwrap();
        assert!(!confirm_restart(
            &state,
            || panic!("already asking"),
            || panic!("already asking")
        ));
        drop(claim);
    }

    #[test]
    fn the_restart_warning_says_where_to_restart_from_later() {
        for installed in [update(), moved()] {
            let message = installed.discard_prompt().message;
            for part in [
                "discards the captures on your shelf",
                "Choose Later to copy or save",
                "Check for updates…",
            ] {
                assert!(message.contains(part), "{part}: {message}");
            }
        }
    }
}

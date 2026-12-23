//! The current capture and its annotations live only in memory, so whatever
//! ends this process discards them. Updates, moves and the restart after them
//! go through `guard`. The Screen Recording relaunch cannot: it can run inside
//! a capture, which `guard` would wait for. `permission` checks for a held
//! capture itself and warns with `ask`. Quit in the tray menu is the user's
//! own request to end the app and does not warn.

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

use crate::selection::Hold;
use crate::state::AppState;

/// For a dialog that sends the user off to quit by hand. Put it before the
/// step that quits.
pub const SAVE_FIRST: &str = "\n\nFirst copy or save the capture you have open. It is kept only \
                              in memory, so quitting or relaunching discards it.";

pub fn held(app: &AppHandle) -> Option<u64> {
    app.state::<AppState>().held_capture()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// Nothing has changed yet.
    Before,
    /// The work is done and only the restart is left.
    After,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The user kept the capture, so the work was not done.
    Declined,
    /// The work is done, but the user kept a capture that arrived meanwhile.
    Kept,
    /// The work is done and this process may end.
    Finished,
}

/// Do `work`, after which this process has to end, without silently losing a
/// capture or cutting a selection short. Ask before it, because the Windows
/// updater exits inside it, and again after it only about a capture the user
/// has not agreed to lose.
///
/// Waits for the selection in progress, so never call it from a capture.
pub fn guard<E>(
    state: &AppState,
    ask: impl Fn(Stage) -> bool,
    work: impl FnOnce() -> Result<(), E>,
) -> Result<Outcome, E> {
    let hold = state.selection.hold();
    let Some((hold, agreed)) = consent(state, hold, None, || ask(Stage::Before)) else {
        return Ok(Outcome::Declined);
    };
    work()?;
    let Some((hold, _)) = consent(state, hold, agreed, || ask(Stage::After)) else {
        return Ok(Outcome::Kept);
    };
    // The process ends next, so no capture may start again.
    std::mem::forget(hold);
    Ok(Outcome::Finished)
}

/// `hold`, once the user has given up every capture that is open, and the last
/// one given up. `None` when the user keeps one.
fn consent<'a>(
    state: &'a AppState,
    mut hold: Hold<'a>,
    mut agreed: Option<u64>,
    ask: impl Fn() -> bool,
) -> Option<(Hold<'a>, Option<u64>)> {
    loop {
        let open = state.held_capture();
        if open.is_none() || open == agreed {
            return Some((hold, agreed));
        }
        // The question can stay up for long, so captures go on behind it.
        drop(hold);
        if !ask() {
            return None;
        }
        // The answer covers whichever capture is open by now, but not one that
        // is still being selected.
        agreed = state.held_capture();
        hold = state.selection.hold();
    }
}

pub struct Prompt {
    pub title: &'static str,
    pub message: String,
    /// The button that gives the capture up.
    pub proceed: &'static str,
}

/// Whether the user gave the capture up. Blocks, so never on the main thread.
pub fn ask(app: &AppHandle, prompt: Prompt) -> bool {
    let answer = app
        .dialog()
        .message(prompt.message)
        .title(prompt.title)
        .kind(MessageDialogKind::Warning)
        .buttons(buttons(prompt.proceed))
        .blocking_show_with_result();
    consents(&answer, prompt.proceed)
}

/// The first button is the default, and this can appear while the user is
/// typing in the editor: Return must not discard the capture. The dialog
/// plugin reports Escape, the close button and an alert that failed to open
/// as the last button, so that one must not discard it either.
fn buttons(proceed: &str) -> MessageDialogButtons {
    MessageDialogButtons::YesNoCancelCustom("Later".into(), proceed.into(), "Cancel".into())
}

fn consents(answer: &MessageDialogResult, proceed: &str) -> bool {
    *answer == MessageDialogResult::Custom(proceed.into())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::time::Duration;

    use super::*;
    use crate::state::Capture;

    fn done() -> Result<(), String> {
        Ok(())
    }

    fn take_capture(state: &AppState) {
        *state.capture.lock().unwrap() = Some(Capture::new(vec![1]));
    }

    fn with_capture() -> AppState {
        let state = AppState::default();
        take_capture(&state);
        state
    }

    /// Finish the selection in progress the way the overlay does, but only
    /// after `guard` had every chance to go ahead without it.
    fn finish_later<'scope>(
        scope: &'scope std::thread::Scope<'scope, '_>,
        state: &'scope AppState,
        confirmed: bool,
    ) {
        assert!(state.selection.active());
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            if confirmed {
                take_capture(state);
            }
            state.selection.end();
        });
    }

    #[test]
    fn without_a_capture_nothing_is_asked() {
        let state = AppState::default();
        let outcome = guard(&state, |_| panic!("nothing to lose"), done);
        assert_eq!(outcome, Ok(Outcome::Finished));
    }

    #[test]
    fn keeping_the_capture_leaves_the_work_undone() {
        let outcome = guard(
            &with_capture(),
            |stage| {
                assert_eq!(stage, Stage::Before);
                false
            },
            || -> Result<(), String> { panic!("the user chose Later") },
        );
        assert_eq!(outcome, Ok(Outcome::Declined));
    }

    #[test]
    fn a_capture_given_up_is_asked_about_once() {
        let asked = RefCell::new(Vec::new());
        let outcome = guard(
            &with_capture(),
            |stage| {
                asked.borrow_mut().push(stage);
                true
            },
            done,
        );
        assert_eq!(outcome, Ok(Outcome::Finished));
        assert_eq!(*asked.borrow(), [Stage::Before]);
    }

    /// An image can be opened while the work holds off new selections.
    #[test]
    fn a_capture_that_arrives_during_the_work_can_still_be_kept() {
        for state in [AppState::default(), with_capture()] {
            let outcome = guard(
                &state,
                |stage| stage == Stage::Before,
                || {
                    take_capture(&state);
                    done()
                },
            );
            assert_eq!(outcome, Ok(Outcome::Kept));
        }
    }

    #[test]
    fn a_capture_replaced_behind_the_warning_is_covered_by_it() {
        let state = with_capture();
        let outcome = guard(
            &state,
            |stage| {
                assert_eq!(stage, Stage::Before);
                take_capture(&state);
                true
            },
            done,
        );
        assert_eq!(outcome, Ok(Outcome::Finished));
    }

    #[test]
    fn work_that_fails_does_not_end_the_process() {
        let outcome = guard(
            &with_capture(),
            |stage| {
                assert_eq!(stage, Stage::Before);
                true
            },
            || Err("no space"),
        );
        assert_eq!(outcome, Err("no space"));
    }

    #[test]
    fn a_selection_in_progress_is_finished_and_its_capture_can_be_kept() {
        let state = AppState::default();
        assert!(state.selection.begin());
        std::thread::scope(|scope| {
            finish_later(scope, &state, true);
            let outcome = guard(
                &state,
                |stage| {
                    assert_eq!(stage, Stage::Before);
                    false
                },
                || -> Result<(), String> { panic!("the user chose Later") },
            );
            assert_eq!(outcome, Ok(Outcome::Declined));
        });
    }

    #[test]
    fn a_cancelled_selection_leaves_nothing_to_ask_about() {
        let state = AppState::default();
        assert!(state.selection.begin());
        std::thread::scope(|scope| {
            finish_later(scope, &state, false);
            let outcome = guard(
                &state,
                |_| panic!("nothing to lose"),
                || {
                    assert!(!state.selection.active(), "it was still in progress");
                    done()
                },
            );
            assert_eq!(outcome, Ok(Outcome::Finished));
        });
    }

    #[test]
    fn a_selection_begun_behind_the_warning_gets_a_warning_of_its_own() {
        let state = with_capture();
        let asked = RefCell::new(0);
        std::thread::scope(|scope| {
            let outcome = guard(
                &state,
                |stage| {
                    assert_eq!(stage, Stage::Before);
                    *asked.borrow_mut() += 1;
                    if *asked.borrow() == 1 {
                        assert!(state.selection.begin(), "captures go on behind it");
                        finish_later(scope, &state, true);
                        return true;
                    }
                    false
                },
                || -> Result<(), String> { panic!("the new capture was kept") },
            );
            assert_eq!(outcome, Ok(Outcome::Declined));
        });
        assert_eq!(*asked.borrow(), 2);
    }

    #[test]
    fn no_selection_can_start_until_the_work_is_over_and_the_process_stays() {
        let state = with_capture();
        let blocked = || assert!(!state.selection.begin(), "it would be cut short");

        let failed = guard(
            &state,
            |_| true,
            || {
                blocked();
                Err("no space")
            },
        );
        assert_eq!(failed, Err("no space"));
        assert!(state.selection.begin());
        state.selection.end();

        let finished = guard(
            &state,
            |_| true,
            || {
                blocked();
                done()
            },
        );
        assert_eq!(finished, Ok(Outcome::Finished));
        blocked();
    }

    #[test]
    fn neither_return_nor_dismissing_the_warning_gives_a_capture_up() {
        use MessageDialogButtons::{OkCancelCustom, YesNoCancelCustom};
        let discard = "Discard and update";
        let (default, dismissed) = match buttons(discard) {
            OkCancelCustom(first, last) | YesNoCancelCustom(first, _, last) => (first, last),
            other => panic!("unlabelled buttons: {other:?}"),
        };
        assert_eq!(default, "Later");
        // macOS gives Escape only to a button with exactly this title.
        assert_eq!(dismissed, "Cancel");
        for answer in [
            MessageDialogResult::Custom(default),
            MessageDialogResult::Custom(dismissed),
            MessageDialogResult::Cancel,
        ] {
            assert!(!consents(&answer, discard), "{answer:?}");
        }
        assert!(consents(
            &MessageDialogResult::Custom(discard.into()),
            discard
        ));
    }
}

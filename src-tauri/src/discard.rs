//! An update, a move or a relaunch ends this process, and the current capture
//! and its annotations live only in memory. Check here before any of them.

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

use crate::state::AppState;

/// For a dialog that sends the user off to quit by hand.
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
/// capture. Ask before it, because the Windows updater exits inside it, and
/// again after it only about a capture the user has not agreed to lose.
pub fn guard<E>(
    held: impl Fn() -> Option<u64>,
    ask: impl Fn(Stage) -> bool,
    work: impl FnOnce() -> Result<(), E>,
) -> Result<Outcome, E> {
    let mut agreed = held();
    if agreed.is_some() {
        if !ask(Stage::Before) {
            return Ok(Outcome::Declined);
        }
        // The warning was about whichever capture was open when it was answered.
        agreed = held();
    }
    work()?;
    let now = held();
    if now.is_some() && now != agreed && !ask(Stage::After) {
        return Ok(Outcome::Kept);
    }
    Ok(Outcome::Finished)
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
    use std::cell::{Cell, RefCell};

    use super::*;

    fn done() -> Result<(), String> {
        Ok(())
    }

    #[test]
    fn without_a_capture_nothing_is_asked() {
        let outcome = guard(|| None, |_| panic!("nothing to lose"), done);
        assert_eq!(outcome, Ok(Outcome::Finished));
    }

    #[test]
    fn keeping_the_capture_leaves_the_work_undone() {
        let outcome = guard(
            || Some(1),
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
            || Some(1),
            |stage| {
                asked.borrow_mut().push(stage);
                true
            },
            done,
        );
        assert_eq!(outcome, Ok(Outcome::Finished));
        assert_eq!(*asked.borrow(), [Stage::Before]);
    }

    #[test]
    fn a_capture_that_arrives_during_the_work_can_still_be_kept() {
        for before in [None, Some(1)] {
            let held = Cell::new(before);
            let outcome = guard(
                || held.get(),
                |stage| stage == Stage::Before,
                || {
                    held.set(Some(2));
                    done()
                },
            );
            assert_eq!(outcome, Ok(Outcome::Kept), "{before:?}");
        }
    }

    #[test]
    fn a_capture_replaced_behind_the_warning_is_covered_by_it() {
        let held = Cell::new(Some(1));
        let outcome = guard(
            || held.get(),
            |stage| {
                assert_eq!(stage, Stage::Before);
                held.set(Some(2));
                true
            },
            done,
        );
        assert_eq!(outcome, Ok(Outcome::Finished));
    }

    #[test]
    fn work_that_fails_does_not_end_the_process() {
        let outcome = guard(
            || Some(1),
            |stage| {
                assert_eq!(stage, Stage::Before);
                true
            },
            || Err("no space"),
        );
        assert_eq!(outcome, Err("no space"));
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

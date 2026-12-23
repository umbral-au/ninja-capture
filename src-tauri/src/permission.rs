//! macOS Screen Recording permission. Without it `CGWindowListCreateImage`
//! does not fail: it returns the wallpaper with no windows, so the overlay
//! would show an empty desktop. Check first and drive the fix instead.
//!
//! macOS never lets an app grant itself the permission, but everything
//! around that one click is automated here: a stale entry (left by a build
//! with a different signature) is reset, the system prompt is triggered, the
//! grant is watched for, and the app relaunches itself because macOS applies
//! a new grant only to a fresh process. The same holds for the check: a
//! process that asked before the grant keeps being told "no", so the watch
//! asks a fresh copy of the executable each time.

#[cfg(target_os = "macos")]
mod mac {
    use std::time::Duration;

    use tauri::{AppHandle, Manager};
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    use super::grant::{self, Probe, Prompt, Step};
    use crate::discard;
    use crate::ending::{self, Blocker};
    use crate::state::AppState;

    const WATCH_SECONDS: u32 = 5 * 60;

    /// Private argument: answer whether this fresh process sees the grant.
    pub const PROBE: &str = "--screen-recording-granted";

    pub fn granted() -> bool {
        // SAFETY: plain CoreGraphics calls with no arguments.
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    /// Registers the app in the Screen Recording list and shows the system
    /// prompt (once per entry). Returns the state after the request.
    fn request() -> bool {
        // SAFETY: as above.
        unsafe { CGRequestScreenCaptureAccess() }
    }

    /// Drop this app's own entry so the system prompt appears again and a
    /// grant recorded against an older signature stops shadowing the real
    /// state. `tccutil` only touches the named bundle and needs no root for
    /// the current user.
    fn reset_own_entry(app: &AppHandle) {
        let identifier = app.config().identifier.clone();
        match std::process::Command::new("tccutil")
            .args(["reset", "ScreenCapture", &identifier])
            .output()
        {
            Ok(output) if output.status.success() => {}
            Ok(output) => eprintln!(
                "axio-capture: tccutil: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
            Err(error) => eprintln!("axio-capture: tccutil: {error}"),
        }
    }

    /// Ask a new copy of this executable, which is not held to the answer
    /// this process was given before the grant.
    fn ask_fresh_process() -> Probe {
        std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).arg(PROBE).status())
            .map_or(Probe::Unknown, |status| Probe::from_exit(status.code()))
    }

    fn holds_capture(app: &AppHandle) -> bool {
        discard::held(app).is_some()
    }

    pub fn ensure(app: &AppHandle) -> Result<(), ()> {
        let step = grant::step(granted(), ask_fresh_process);
        match step {
            Step::Capture => return Ok(()),
            Step::Relaunch => {
                if let Some(task) = grant::cut_short_by(&relaunch(app)) {
                    app.dialog()
                        .message(format!(
                            "Screen Recording is on, and Axio Capture has to relaunch to apply \
                             it.\n\n{}",
                            ending::busy(task)
                        ))
                        .title("Permission granted")
                        .blocking_show();
                }
                return Err(());
            }
            Step::Ask => reset_own_entry(app),
            Step::AskWithoutReset => {
                eprintln!("axio-capture: could not check the Screen Recording grant");
            }
        }
        if request() {
            return Ok(());
        }

        let open = app
            .dialog()
            .message(grant::explain(
                step == Step::AskWithoutReset,
                holds_capture(app),
            ))
            .title("Screen Recording permission needed")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Open System Settings".into(),
                "Not now".into(),
            ))
            .blocking_show();
        if !open {
            return Err(());
        }
        let _ = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            .spawn();
        let app = app.clone();
        std::thread::spawn(move || {
            let pause = || std::thread::sleep(Duration::from_secs(1));
            let state = app.state::<AppState>();
            let attempt = || grant::relaunch_from_watch(&state, || relaunch(&app));
            grant::watch(ask_fresh_process, attempt, pause, WATCH_SECONDS);
        });
        Err(())
    }

    /// A relaunch is the only way a running process picks the grant up.
    fn relaunch(app: &AppHandle) -> Result<bool, Blocker> {
        let confirmed = grant::confirm_relaunch(&app.state(), |prompt| ask(app, prompt));
        if confirmed == Ok(true) {
            ending::finish(app);
        }
        confirmed
    }

    fn ask(app: &AppHandle, prompt: &Prompt) -> bool {
        let title = "Permission granted";
        if prompt.can_wait {
            return discard::ask(
                app,
                discard::Prompt {
                    title,
                    message: prompt.message.into(),
                    proceed: "Relaunch now",
                },
            );
        }
        app.dialog()
            .message(prompt.message)
            .title(title)
            .blocking_show();
        true
    }

    /// Answer the probe and exit before any window, tray or instance lock.
    pub fn answer_probe() {
        if std::env::args().nth(1).as_deref() == Some(PROBE) {
            std::process::exit(if granted() { 0 } else { 1 });
        }
    }
}

#[cfg(any(target_os = "macos", test))]
mod grant {
    use crate::ending::{Blocker, Task};
    use crate::state::AppState;

    #[derive(Debug, PartialEq)]
    pub enum Step {
        Capture,
        Relaunch,
        /// Reset the app's own entry, then ask.
        Ask,
        /// The grant may be there, so a reset could wipe it.
        AskWithoutReset,
    }

    /// What a fresh process said about the grant.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Probe {
        Granted,
        Denied,
        /// It did not start, or did not get as far as answering.
        Unknown,
    }

    impl Probe {
        /// `answer_probe` exits with 0 or 1; anything else is not an answer.
        pub fn from_exit(code: Option<i32>) -> Self {
            match code {
                Some(0) => Self::Granted,
                Some(1) => Self::Denied,
                _ => Self::Unknown,
            }
        }
    }

    /// macOS keeps answering "not granted" to a process that asked before
    /// the grant, so only a process started afterwards can see it.
    pub fn step(this_process: bool, fresh_process: impl FnOnce() -> Probe) -> Step {
        if this_process {
            return Step::Capture;
        }
        match fresh_process() {
            Probe::Granted => Step::Relaunch,
            Probe::Denied => Step::Ask,
            Probe::Unknown => Step::AskWithoutReset,
        }
    }

    /// Why capture cannot start and what to do about it. The advice to save an
    /// open capture comes before any step that quits the app.
    pub fn explain(unsure: bool, holds_capture: bool) -> String {
        let (reason, turn_on) = if unsure {
            (
                "Axio Capture could not check its Screen Recording permission and has left the \
                 setting alone.",
                "If it is already on, choose Quit from the menu bar icon and open Axio Capture \
                 again. If it is off, turn on Axio Capture",
            )
        } else {
            (
                "Axio Capture needs Screen Recording permission to see the screen; without it \
                 macOS only hands over the wallpaper.",
                "Turn on Axio Capture",
            )
        };
        let draft = if holds_capture {
            crate::discard::SAVE_FIRST
        } else {
            ""
        };
        format!(
            "{reason}{draft}\n\n{turn_on} in the Screen Recording list. If macOS offers Quit & \
             Reopen, choose it. Otherwise Axio Capture relaunches itself within a few seconds; if \
             it does not, choose Quit from its menu bar icon and open it again."
        )
    }

    #[derive(Debug, PartialEq)]
    pub struct Prompt {
        pub message: &'static str,
        /// Offer to relaunch later instead.
        pub can_wait: bool,
    }

    pub fn relaunch_prompt(holds_capture: bool) -> Prompt {
        if holds_capture {
            Prompt {
                message: "Screen Recording is on. Axio Capture has to relaunch to apply it, and \
                          that will discard the capture you have open and its annotations.\n\n\
                          Choose Later to copy or save it first. Your next capture will ask again.",
                can_wait: true,
            }
        } else {
            Prompt {
                message: "Screen Recording is on. Axio Capture will relaunch now to apply it; \
                          press the capture shortcut again afterwards.",
                can_wait: false,
            }
        }
    }

    /// Whether to relaunch now, or what else is ending the process. The watch
    /// and a new capture attempt can both see the grant, so only one prompt is
    /// up at a time; declining it lets a later attempt ask again.
    ///
    /// Never waits. A capture attempt gets here before its selection has ended,
    /// and an update or a move may be waiting for exactly that.
    pub fn confirm_relaunch(
        state: &AppState,
        ask: impl Fn(&Prompt) -> bool,
    ) -> Result<bool, Blocker> {
        let claim = state.endings.claim(Task::Relaunch)?;
        let holds_capture = || state.held_capture().is_some();
        loop {
            let prompt = relaunch_prompt(holds_capture());
            if !ask(&prompt) {
                return Ok(false);
            }
            // An image opened while the plain prompt was up still needs the warning.
            if prompt.can_wait || !holds_capture() {
                std::mem::forget(claim);
                return Ok(true);
            }
        }
    }

    /// The update or move that a relaunch would have cut short.
    pub fn cut_short_by(relaunch: &Result<bool, Blocker>) -> Option<Task> {
        match relaunch {
            Err(Blocker::Running(task @ (Task::Update | Task::Move))) => Some(*task),
            _ => None,
        }
    }

    /// Whether the watch is over. It goes on while a selection, an update or a
    /// move is in progress, and tries again after it.
    pub fn relaunch_from_watch(
        state: &AppState,
        relaunch: impl FnOnce() -> Result<bool, Blocker>,
    ) -> bool {
        !state.selection.active() && cut_short_by(&relaunch()).is_none()
    }

    /// Pause, then probe, up to `limit` times, until a probe sees the grant and
    /// `attempt` settles the relaunch.
    pub fn watch(
        mut probe: impl FnMut() -> Probe,
        mut attempt: impl FnMut() -> bool,
        mut pause: impl FnMut(),
        limit: u32,
    ) -> bool {
        for _ in 0..limit {
            pause();
            if probe() == Probe::Granted && attempt() {
                return true;
            }
        }
        false
    }

    #[cfg(test)]
    mod tests {
        use std::cell::Cell;
        use std::time::Duration;

        use super::*;
        use crate::discard::Outcome;
        use crate::ending::{Installed, install};
        use crate::state::Capture;

        fn open_image(state: &AppState) {
            *state.capture.lock().unwrap() = Some(Capture::new(vec![1]));
        }

        #[test]
        fn a_grant_this_process_can_see_goes_straight_to_capture() {
            assert_eq!(step(true, || panic!("no probe needed")), Step::Capture);
        }

        /// The defect in 0.1.1 and 0.2.0: macOS keeps answering "no" to the
        /// process that asked before the grant, so the app never relaunched
        /// and the next capture reset the grant the user had just given.
        #[test]
        fn a_grant_only_a_fresh_process_can_see_relaunches_instead_of_asking_again() {
            assert_eq!(step(false, || Probe::Granted), Step::Relaunch);
        }

        #[test]
        fn no_grant_anywhere_asks_for_it() {
            assert_eq!(step(false, || Probe::Denied), Step::Ask);
        }

        /// A reset here could wipe a grant the probe merely failed to report.
        #[test]
        fn a_probe_without_an_answer_asks_but_leaves_the_entry_alone() {
            assert_eq!(step(false, || Probe::Unknown), Step::AskWithoutReset);
        }

        #[test]
        fn only_the_probes_own_exit_codes_count_as_an_answer() {
            assert_eq!(Probe::from_exit(Some(0)), Probe::Granted);
            assert_eq!(Probe::from_exit(Some(1)), Probe::Denied);
            for code in [Some(2), Some(101), None] {
                assert_eq!(Probe::from_exit(code), Probe::Unknown, "{code:?}");
            }
        }

        #[test]
        fn the_explanation_does_not_claim_a_missing_grant_it_could_not_check() {
            assert!(explain(false, false).contains("needs Screen Recording permission"));
            let unsure = explain(true, false);
            assert!(!unsure.contains("needs Screen Recording permission"));
            assert!(unsure.contains("could not check"), "{unsure}");
        }

        #[test]
        fn the_explanation_warns_about_an_open_capture_before_the_user_quits() {
            assert!(!explain(false, false).contains("only in memory"));
            for unsure in [false, true] {
                let message = explain(unsure, true);
                let save = message.find("First copy or save the capture").unwrap();
                let quit = message.find("Quit").unwrap();
                assert!(save < quit, "{message}");
            }
        }

        #[test]
        fn a_relaunch_warns_and_can_wait_only_when_a_capture_would_be_lost() {
            let plain = relaunch_prompt(false);
            assert!(!plain.can_wait);
            assert!(!plain.message.contains("discard"));
            let warning = relaunch_prompt(true);
            assert!(warning.can_wait);
            assert!(warning.message.contains("discard"));
        }

        #[test]
        fn choosing_later_lets_the_next_attempt_ask_again() {
            let state = AppState::default();
            open_image(&state);
            assert_eq!(confirm_relaunch(&state, |_| false), Ok(false));
            assert_eq!(confirm_relaunch(&state, |_| true), Ok(true));
        }

        #[test]
        fn a_second_attempt_does_not_stack_another_prompt() {
            let state = AppState::default();
            open_image(&state);
            let relaunching = confirm_relaunch(&state, |_| {
                let second = confirm_relaunch(&state, |_| panic!("already asking"));
                assert_eq!(second, Err(Blocker::Running(Task::Relaunch)));
                assert_eq!(cut_short_by(&second), None, "the first prompt is enough");
                true
            });
            assert_eq!(relaunching, Ok(true));
        }

        #[test]
        fn a_capture_opened_behind_the_plain_prompt_still_gets_the_warning() {
            let state = AppState::default();
            let warned = Cell::new(false);
            let relaunching = confirm_relaunch(&state, |prompt| {
                open_image(&state);
                warned.set(prompt.can_wait);
                !prompt.can_wait
            });
            assert!(warned.get());
            assert_eq!(relaunching, Ok(false));
        }

        /// The capture that finds the grant has not ended its selection yet, and
        /// the update waits for that. Waiting for the update here would hang both.
        #[test]
        fn a_relaunch_from_a_capture_does_not_wait_for_an_update_that_waits_for_it() {
            let state = AppState::default();
            assert!(state.selection.begin());
            let claim = state.endings.claim(Task::Update).unwrap();
            std::thread::scope(|scope| {
                let update = scope.spawn(|| {
                    install(
                        &state,
                        claim,
                        || Ok::<_, String>(()),
                        |_| panic!("nothing to lose"),
                        |()| {
                            assert!(!state.selection.active(), "it was still in progress");
                            Ok(Installed::Update {
                                version: "0.3.0".into(),
                            })
                        },
                    )
                });
                std::thread::sleep(Duration::from_millis(100));
                let relaunch = confirm_relaunch(&state, |_| panic!("the update is running"));
                assert_eq!(cut_short_by(&relaunch), Some(Task::Update));
                // `begin_capture` then gives up and ends the selection.
                state.selection.end();
                assert_eq!(update.join().unwrap(), Ok(Outcome::Finished));
            });
        }

        #[test]
        fn a_relaunch_can_be_claimed_while_its_own_capture_is_in_progress() {
            let state = AppState::default();
            assert!(state.selection.begin());
            assert_eq!(confirm_relaunch(&state, |_| true), Ok(true));
        }

        #[test]
        fn the_watch_tries_again_after_an_update_and_after_a_selection() {
            let state = AppState::default();
            let update = Cell::new(Some(state.endings.claim(Task::Update).unwrap()));
            let mut pauses = 0;
            let asked = Cell::new(0);
            let settled = watch(
                || Probe::Granted,
                || {
                    relaunch_from_watch(&state, || {
                        confirm_relaunch(&state, |_| {
                            asked.set(asked.get() + 1);
                            false
                        })
                    })
                },
                || {
                    pauses += 1;
                    match pauses {
                        2 => {
                            drop(update.take());
                            assert!(state.selection.begin());
                        }
                        3 => state.selection.end(),
                        _ => {}
                    }
                },
                10,
            );
            assert!(settled);
            assert_eq!((pauses, asked.get()), (3, 1));
        }

        #[test]
        fn the_watch_ends_when_a_probe_reports_the_grant() {
            use Probe::{Denied, Granted, Unknown};
            let mut answers = [Denied, Unknown, Granted, Granted].into_iter();
            let mut pauses = 0;
            assert!(watch(
                || answers.next().unwrap(),
                || true,
                || pauses += 1,
                10
            ));
            assert_eq!(pauses, 3);
        }

        #[test]
        fn the_watch_gives_up_after_its_limit() {
            let mut probes = 0;
            let seen = watch(
                || {
                    probes += 1;
                    Probe::Denied
                },
                || panic!("there is no grant to relaunch for"),
                || {},
                5,
            );
            assert!(!seen);
            assert_eq!(probes, 5);
        }
    }
}

/// `Ok(())` when capture may proceed. On refusal the user has already seen
/// the explanation; the caller only has to abort quietly.
pub fn ensure_screen_capture(app: &tauri::AppHandle) -> Result<(), ()> {
    #[cfg(target_os = "macos")]
    {
        mac::ensure(app)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Ok(())
    }
}

/// Call first in `run`: a probe launch must answer and leave.
pub fn answer_probe() {
    #[cfg(target_os = "macos")]
    mac::answer_probe();
}

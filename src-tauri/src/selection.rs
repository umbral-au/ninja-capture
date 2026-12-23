//! Whose turn it is: a region selection, or work that ends the process and
//! would take the selection down with it.

use std::sync::{Condvar, Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Turn {
    #[default]
    Free,
    /// From the shortcut until the overlays are gone.
    Selecting,
    /// An install or a restart is keeping new captures from starting.
    Held,
}

#[derive(Default)]
pub struct Selection {
    turn: Mutex<Turn>,
    freed: Condvar,
}

impl Selection {
    /// Whether a new capture may start; if so, it has to call `end`.
    pub fn begin(&self) -> bool {
        let mut turn = self.turn();
        if *turn != Turn::Free {
            return false;
        }
        *turn = Turn::Selecting;
        true
    }

    /// Does nothing unless a capture is in progress, so a second overlay that
    /// cancels late cannot release a hold.
    pub fn end(&self) {
        self.release(Turn::Selecting);
    }

    pub fn active(&self) -> bool {
        *self.turn() == Turn::Selecting
    }

    /// Wait for the selection in progress, then keep new ones from starting.
    /// Never call this from a capture: it would wait for itself.
    pub fn hold(&self) -> Hold<'_> {
        let mut turn = self
            .freed
            .wait_while(self.turn(), |turn| *turn != Turn::Free)
            .expect("selection lock");
        *turn = Turn::Held;
        Hold(self)
    }

    /// Let the selection in progress finish, before showing a dialog that
    /// would take the focus from it.
    pub fn wait(&self) {
        drop(self.hold());
    }

    fn release(&self, holder: Turn) {
        let mut turn = self.turn();
        if *turn == holder {
            *turn = Turn::Free;
            self.freed.notify_all();
        }
    }

    fn turn(&self) -> MutexGuard<'_, Turn> {
        self.turn.lock().expect("selection lock")
    }
}

/// Keeps new captures from starting until it is dropped.
pub struct Hold<'a>(&'a Selection);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.0.release(Turn::Held);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_second_capture_waits_for_its_turn() {
        let selection = Selection::default();
        assert!(selection.begin());
        assert!(selection.active());
        assert!(!selection.begin());
        selection.end();
        assert!(!selection.active());
        assert!(selection.begin());
    }

    #[test]
    fn a_hold_starts_when_the_selection_ends_and_keeps_new_ones_out() {
        let selection = Selection::default();
        assert!(selection.begin());
        let (held, is_held) = channel();
        let (release, released) = channel::<()>();
        let waiting = &selection;
        std::thread::scope(|scope| {
            // Owned here, so a failed assertion lets the thread end as well.
            let release = release;
            scope.spawn(move || {
                let hold = waiting.hold();
                held.send(()).unwrap();
                let _ = released.recv();
                drop(hold);
            });
            assert!(
                is_held.recv_timeout(Duration::from_millis(100)).is_err(),
                "the selection was still in progress"
            );
            selection.end();
            is_held.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(!selection.begin());
            assert!(!selection.active());
            release.send(()).unwrap();
        });
        assert!(selection.begin());
    }

    /// Each monitor has its own overlay page, and two can answer at once.
    #[test]
    fn a_late_cancel_does_not_release_a_hold() {
        let selection = Selection::default();
        let hold = selection.hold();
        selection.end();
        assert!(!selection.begin());
        drop(hold);
        assert!(selection.begin());
    }
}

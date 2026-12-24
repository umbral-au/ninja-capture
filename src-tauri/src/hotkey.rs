//! Global shortcuts, one per action. Changing one leaves the others alone.

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::state::AppState;
use crate::{overlay, shelf_window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Capture,
    Shelf,
}

impl Action {
    fn run(self, app: &AppHandle) {
        match self {
            Self::Capture => overlay::begin_capture(app.clone()),
            // The plugin holds its lock while it calls this. On Windows building
            // the window lets the next press in, which would wait for that lock.
            Self::Shelf => {
                let app = app.clone();
                std::thread::spawn(move || shelf_window::toggle(&app));
            }
        }
    }

    fn does(self) -> &'static str {
        match self {
            Self::Capture => "takes a capture",
            Self::Shelf => "opens the shelf",
        }
    }
}

pub fn parse(text: &str) -> Result<Shortcut, String> {
    text.trim()
        .parse::<Shortcut>()
        .map_err(|error| format!("\"{text}\" is not a valid shortcut: {error}"))
}

/// Which shortcut does what now.
#[derive(Default)]
pub struct Bindings(Vec<(Action, Shortcut)>);

impl Bindings {
    fn holds(&self, action: Action, shortcut: Shortcut) -> bool {
        self.0.contains(&(action, shortcut))
    }

    /// Give `action` the shortcut `next`, or none. The old one goes only after
    /// the new one works, so a refusal changes nothing.
    fn bind(
        &mut self,
        action: Action,
        next: Option<Shortcut>,
        mut register: impl FnMut(Shortcut) -> Result<(), String>,
        mut unregister: impl FnMut(Shortcut) -> Result<(), String>,
    ) -> Result<(), String> {
        let current = self
            .0
            .iter()
            .find(|(held, _)| *held == action)
            .map(|(_, shortcut)| *shortcut);
        if current == next {
            return Ok(());
        }
        if let Some(next) = next {
            if let Some((other, _)) = self.0.iter().find(|(_, shortcut)| *shortcut == next) {
                return Err(format!("\"{next}\" already {}", other.does()));
            }
            register(next)?;
        }
        if let Some(current) = current {
            if let Err(error) = unregister(current) {
                if let Some(next) = next {
                    let _ = unregister(next);
                }
                return Err(error);
            }
        }
        self.0.retain(|(held, _)| *held != action);
        self.0.extend(next.map(|next| (action, next)));
        Ok(())
    }
}

/// Whether `text` is what does `action` now.
pub fn works(app: &AppHandle, action: Action, text: &str) -> bool {
    let state = app.state::<AppState>();
    let Ok(shortcut) = parse(text) else {
        return false;
    };
    state
        .bindings
        .lock()
        .is_ok_and(|bindings| bindings.holds(action, shortcut))
}

/// Call this on the main thread: the plugin works there, and waiting for it
/// from another thread while holding the bindings could wait forever.
pub fn bind(app: &AppHandle, action: Action, text: Option<&str>) -> Result<(), String> {
    let next = text.map(parse).transpose()?;
    let state = app.state::<AppState>();
    let manager = app.global_shortcut();
    state.bindings.lock().map_err(|e| e.to_string())?.bind(
        action,
        next,
        |shortcut| {
            manager
                .on_shortcut(shortcut, move |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        action.run(app);
                    }
                })
                .map_err(|error| format!("could not register \"{shortcut}\": {error}"))
        },
        |shortcut| manager.unregister(shortcut).map_err(|e| e.to_string()),
    )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// The operating system: what is registered, and what it refuses.
    #[derive(Default)]
    struct System {
        live: RefCell<Vec<Shortcut>>,
        taken: Vec<Shortcut>,
        stuck: Vec<Shortcut>,
    }

    fn key(text: &str) -> Shortcut {
        parse(text).unwrap()
    }

    fn bind(
        bindings: &mut Bindings,
        system: &System,
        action: Action,
        next: Option<&str>,
    ) -> Result<(), String> {
        bindings.bind(
            action,
            next.map(key),
            |shortcut| {
                if system.taken.contains(&shortcut) {
                    return Err("taken".into());
                }
                assert!(!system.live.borrow().contains(&shortcut), "twice");
                system.live.borrow_mut().push(shortcut);
                Ok(())
            },
            |shortcut| {
                if system.stuck.contains(&shortcut) {
                    return Err("stuck".into());
                }
                system.live.borrow_mut().retain(|live| *live != shortcut);
                Ok(())
            },
        )
    }

    #[test]
    fn changing_one_shortcut_leaves_the_other_working() {
        let (mut bindings, system) = (Bindings::default(), System::default());
        bind(&mut bindings, &system, Action::Capture, Some("Alt+F9")).unwrap();
        bind(&mut bindings, &system, Action::Shelf, Some("Alt+F8")).unwrap();
        bind(&mut bindings, &system, Action::Shelf, Some("Alt+F7")).unwrap();
        assert_eq!(*system.live.borrow(), [key("Alt+F9"), key("Alt+F7")]);
        bind(&mut bindings, &system, Action::Shelf, None).unwrap();
        bind(&mut bindings, &system, Action::Shelf, None).unwrap();
        assert_eq!(*system.live.borrow(), [key("Alt+F9")]);
        bind(&mut bindings, &system, Action::Capture, Some("Alt+F8")).unwrap();
        assert_eq!(*system.live.borrow(), [key("Alt+F8")]);
    }

    #[test]
    fn a_refused_shortcut_leaves_the_working_one() {
        let mut bindings = Bindings::default();
        let system = System {
            taken: vec![key("Alt+F7")],
            ..System::default()
        };
        bind(&mut bindings, &system, Action::Capture, Some("Alt+F9")).unwrap();
        let refused = bind(&mut bindings, &system, Action::Capture, Some("Alt+F7"));
        assert_eq!(refused.unwrap_err(), "taken");
        assert_eq!(*system.live.borrow(), [key("Alt+F9")]);
        assert!(bindings.holds(Action::Capture, key("Alt+F9")));
        assert!(!bindings.holds(Action::Capture, key("Alt+F7")));
        assert!(!bindings.holds(Action::Shelf, key("Alt+F9")));
        // Putting back what already works is not a second registration.
        bind(&mut bindings, &system, Action::Capture, Some("Alt+F9")).unwrap();
        assert_eq!(*system.live.borrow(), [key("Alt+F9")]);
    }

    #[test]
    fn two_actions_cannot_share_a_shortcut() {
        let (mut bindings, system) = (Bindings::default(), System::default());
        bind(&mut bindings, &system, Action::Capture, Some("Alt+F9")).unwrap();
        bind(&mut bindings, &system, Action::Shelf, Some("Alt+F8")).unwrap();
        let refused = bind(&mut bindings, &system, Action::Shelf, Some("Alt+F9")).unwrap_err();
        assert!(refused.contains("takes a capture"), "{refused}");
        let refused = bind(&mut bindings, &system, Action::Capture, Some("Alt+F8")).unwrap_err();
        assert!(refused.contains("opens the shelf"), "{refused}");
        assert_eq!(*system.live.borrow(), [key("Alt+F9"), key("Alt+F8")]);
    }

    #[test]
    fn a_shortcut_that_will_not_go_keeps_its_action() {
        let mut bindings = Bindings::default();
        let system = System {
            stuck: vec![key("Alt+F9")],
            ..System::default()
        };
        bind(&mut bindings, &system, Action::Capture, Some("Alt+F9")).unwrap();
        let refused = bind(&mut bindings, &system, Action::Capture, Some("Alt+F7"));
        assert_eq!(refused.unwrap_err(), "stuck");
        assert_eq!(*system.live.borrow(), [key("Alt+F9")]);
        assert_eq!(bindings.0, [(Action::Capture, key("Alt+F9"))]);
    }
}

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use image::RgbaImage;

use crate::clips::History;
use crate::ending::Endings;
use crate::export;
use crate::hotkey::Bindings;
use crate::selection::Selection;
use crate::settings::Settings;
use crate::shelf::Shelf;
use crate::toolkit::Toolkit;

/// One monitor, frozen at the moment the hotkey fired.
pub struct Screen {
    pub index: usize,
    pub geometry: ScreenGeometry,
    pub image: RgbaImage,
    /// The image encoded once, so every overlay request is a memcpy.
    pub png: Vec<u8>,
}

/// Where the monitor sits, in the units the platform's window placement
/// expects (see `capture::grab_screens`).
#[derive(Clone, Copy, Debug)]
pub struct ScreenGeometry {
    pub index: usize,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Physical pixels per geometry unit, as the platform reports it.
    pub scale_factor: f32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum FocusTarget {
    Editor,
    PreviousApp,
    Unchanged,
}

#[derive(Default)]
pub struct AppState {
    pub screens: Mutex<Vec<Screen>>,
    shelf: Mutex<Shelf>,
    clips: Mutex<History>,
    /// The display whose overlay takes the keyboard.
    pub keyboard: Mutex<Option<usize>>,
    pub selection: Selection,
    pub endings: Endings,
    /// Whether the editor was visible when the capture began, so a cancel
    /// can put it back.
    pub editor_was_visible: AtomicBool,
    pub settings: Mutex<Settings>,
    pub toolkit: Mutex<Toolkit>,
    pub bindings: Mutex<Bindings>,
}

impl AppState {
    pub fn dismissal_focus(&self, active: bool) -> FocusTarget {
        if self.editor_was_visible.swap(false, Ordering::SeqCst) {
            FocusTarget::Editor
        } else if active {
            FocusTarget::PreviousApp
        } else {
            FocusTarget::Unchanged
        }
    }

    pub fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().expect("shelf lock")
    }

    pub fn clips(&self) -> MutexGuard<'_, History> {
        self.clips.lock().expect("clips lock")
    }

    /// Whether ending the process loses a capture. `Shelf::at_risk` says when.
    /// The value changes when there is more to lose.
    pub fn held_capture(&self) -> Option<u64> {
        self.shelf().at_risk(export::serving())
    }

    #[cfg(test)]
    pub fn take_capture(&self) {
        self.shelf().add(vec![1], 0);
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().expect("settings lock").clone()
    }

    pub fn toolkit(&self) -> Toolkit {
        self.toolkit.lock().expect("toolkit lock").clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dismissal_returns_to_the_editor_or_yields_only_if_capture_is_active() {
        let state = AppState::default();
        assert_eq!(state.dismissal_focus(true), FocusTarget::PreviousApp);
        state.editor_was_visible.store(true, Ordering::SeqCst);
        assert_eq!(state.dismissal_focus(true), FocusTarget::Editor);
        assert_eq!(state.dismissal_focus(true), FocusTarget::PreviousApp);
        assert_eq!(state.dismissal_focus(false), FocusTarget::Unchanged);
    }
}

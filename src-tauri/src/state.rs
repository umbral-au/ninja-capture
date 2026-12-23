use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use image::RgbaImage;

use crate::ending::Endings;
use crate::selection::Selection;
use crate::settings::Settings;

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

/// The crop the user confirmed, waiting for (or sitting in) the editor.
pub struct Capture {
    pub id: u64,
    pub png: Vec<u8>,
    /// Opaque editor history. Never written to settings or exported with the PNG.
    pub draft: Option<String>,
}

impl Capture {
    pub fn new(png: Vec<u8>) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            png,
            draft: None,
        }
    }

    pub fn save_draft(&mut self, id: u64, draft: Option<String>) -> Result<(), String> {
        if self.id != id {
            return Err("The capture changed".into());
        }
        self.draft = draft;
        Ok(())
    }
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
    pub capture: Mutex<Option<Capture>>,
    pub selection: Selection,
    pub endings: Endings,
    /// Whether the editor was visible when the capture began, so a cancel
    /// can put it back.
    pub editor_was_visible: AtomicBool,
    pub settings: Mutex<Settings>,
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

    /// The current capture, whose pixels and annotations exist only in memory.
    pub fn held_capture(&self) -> Option<u64> {
        let capture = self.capture.lock().expect("capture lock");
        capture.as_ref().map(|capture| capture.id)
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().expect("settings lock").clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_belongs_to_one_capture_even_when_the_pixels_are_identical() {
        let mut first = Capture::new(vec![1]);
        first.save_draft(first.id, Some("redacted".into())).unwrap();
        assert_eq!(first.draft.as_deref(), Some("redacted"));
        let mut next = Capture::new(vec![1]);
        assert_ne!(first.id, next.id);
        assert!(next.save_draft(first.id, first.draft).is_err());
        assert!(next.draft.is_none());
    }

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

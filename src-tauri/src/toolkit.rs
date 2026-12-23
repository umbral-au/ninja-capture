//! Settings for the shelf, the island and clipboard history. They have their
//! own file because Capture 0.2.1 and older drop what they do not know from
//! `settings.json`, or fall back to all defaults over it.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

const SCHEMA: u32 = 1;

/// Everything here is off until somebody turns it on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Toolkit {
    schema: u32,
    /// `None` registers nothing.
    pub shelf_shortcut: Option<String>,
    /// The small window at the notch, or under the menu bar without one.
    pub island: bool,
    pub clipboard: bool,
    /// Kept across restarts, so a pause never ends by itself.
    pub clipboard_paused: bool,
    /// Apps whose copies are never read, by name or bundle identifier.
    pub clipboard_skip: Vec<String>,
}

impl Default for Toolkit {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            shelf_shortcut: None,
            island: false,
            clipboard: false,
            clipboard_paused: false,
            clipboard_skip: [
                "Passwords",
                "Keychain Access",
                "1Password",
                "Bitwarden",
                "Proton Pass",
                "KeePassXC",
            ]
            .map(String::from)
            .into(),
        }
    }
}

impl Toolkit {
    /// As typed into the panel, without blanks and repeats. The schema is
    /// ours whatever the page sent.
    pub fn tidy(mut self) -> Self {
        self.schema = SCHEMA;
        // Turning it on again should not find it paused.
        self.clipboard_paused &= self.clipboard;
        self.shelf_shortcut = self
            .shelf_shortcut
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());
        let mut seen = HashSet::new();
        self.clipboard_skip = self
            .clipboard_skip
            .iter()
            .map(|app| app.trim())
            .filter(|app| !app.is_empty() && seen.insert(app.to_lowercase()))
            .map(String::from)
            .collect();
        self
    }
}

pub fn path(app: &AppHandle) -> Result<PathBuf> {
    let settings = crate::settings::path(app)?;
    Ok(settings.with_file_name("toolkit.json"))
}

/// The settings, and a message when the file could not be used. It is set
/// aside then, so nothing in it is lost and saving cannot replace it.
pub fn load(path: &Path) -> (Toolkit, Option<String>) {
    let off = |what: String| {
        let message = format!(
            "The settings for the shelf shortcut, the island and clipboard history could not be \
             used, so all three are off. {what}"
        );
        (Toolkit::default(), Some(message))
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (Toolkit::default(), None);
        }
        Err(error) => return off(format!("{}: {error}", path.display())),
    };
    match serde_json::from_slice::<Toolkit>(&bytes) {
        Ok(toolkit) if toolkit.schema == SCHEMA => return (toolkit, None),
        Ok(toolkit) => eprintln!("axio-capture: toolkit.json has schema {}", toolkit.schema),
        Err(error) => eprintln!("axio-capture: toolkit.json: {error}"),
    }
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let aside = path.with_file_name(format!("toolkit.unreadable-{seconds}.json"));
    off(match std::fs::rename(path, &aside) {
        Ok(()) => format!("The old file is now {}", aside.display()),
        Err(error) => format!("{}: {error}", path.display()),
    })
}

/// Written beside the file and then renamed, so a crash leaves the old one.
pub fn save(path: &Path, toolkit: &Toolkit) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let fresh = path.with_extension("json.new");
    let mut file =
        std::fs::File::create(&fresh).with_context(|| format!("creating {}", fresh.display()))?;
    file.write_all(&serde_json::to_vec_pretty(toolkit)?)
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&fresh, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&fresh);
        })
        .with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that goes away with the test, also when it fails.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!(
                "axio-capture-toolkit-{}-{:x}",
                std::process::id(),
                rand::random::<u64>()
            ));
            std::fs::create_dir(&folder).unwrap();
            Self(folder)
        }

        fn file(&self) -> PathBuf {
            self.0.join("toolkit.json")
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = std::fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_new_or_upgraded_install_has_everything_off_and_writes_nothing() {
        let folder = Folder::new();
        let (toolkit, problem) = load(&folder.file());
        assert_eq!((&toolkit, problem), (&Toolkit::default(), None));
        assert!(!toolkit.island && !toolkit.clipboard && toolkit.shelf_shortcut.is_none());
        assert!(folder.names().is_empty());
    }

    #[test]
    fn what_is_saved_comes_back_and_leaves_no_other_file() {
        let folder = Folder::new();
        let toolkit = Toolkit {
            shelf_shortcut: Some("Alt+F8".into()),
            clipboard: true,
            clipboard_paused: true,
            ..Toolkit::default()
        };
        save(&folder.file(), &Toolkit::default()).unwrap();
        save(&folder.file(), &toolkit).unwrap();
        assert_eq!(load(&folder.file()), (toolkit, None));
        assert_eq!(folder.names(), ["toolkit.json"]);
    }

    #[test]
    fn a_missing_value_is_its_default() {
        let folder = Folder::new();
        std::fs::write(folder.file(), r#"{"schema":1,"island":true}"#).unwrap();
        let (toolkit, problem) = load(&folder.file());
        assert!(toolkit.island && !toolkit.clipboard && problem.is_none());
    }

    #[test]
    fn a_file_that_cannot_be_used_is_set_aside_and_everything_is_off() {
        for contents in [
            r#"{"clipboard": "#,
            r#"{"schema":1,"clipboard":"yes"}"#,
            r#"{"schema":2,"clipboard":true}"#,
        ] {
            let folder = Folder::new();
            std::fs::write(folder.file(), contents).unwrap();
            let (toolkit, problem) = load(&folder.file());
            assert_eq!(toolkit, Toolkit::default());
            let names = folder.names();
            assert_eq!(names.len(), 1);
            assert_ne!(names[0], "toolkit.json");
            assert!(problem.unwrap().contains(&names[0]));
            assert_eq!(
                std::fs::read_to_string(folder.0.join(&names[0])).unwrap(),
                contents
            );
        }
    }

    #[test]
    fn a_failed_save_keeps_the_old_file() {
        let folder = Folder::new();
        save(&folder.file(), &Toolkit::default()).unwrap();
        let before = std::fs::read(folder.file()).unwrap();
        // The place the new contents go first is taken by a folder.
        std::fs::create_dir(folder.0.join("toolkit.json.new")).unwrap();
        let changed = Toolkit {
            island: true,
            ..Toolkit::default()
        };
        assert!(save(&folder.file(), &changed).is_err());
        assert_eq!(std::fs::read(folder.file()).unwrap(), before);
    }

    #[test]
    fn what_is_typed_is_tidied() {
        let toolkit = Toolkit {
            schema: 9,
            clipboard_paused: true,
            shelf_shortcut: Some("  ".into()),
            clipboard_skip: [" Passwords ", "", "passwords", "Notes"]
                .map(String::from)
                .into(),
            ..Toolkit::default()
        }
        .tidy();
        assert_eq!(toolkit.schema, SCHEMA);
        assert!(!toolkit.clipboard_paused, "it is off");
        assert_eq!(toolkit.shelf_shortcut, None);
        assert_eq!(toolkit.clipboard_skip, ["Passwords", "Notes"]);
    }

    /// 0.2.1 replaces a `settings.json` it cannot read with defaults, so its
    /// file must hold exactly what that version knows.
    #[test]
    fn capture_0_2_1_still_reads_the_settings_file() {
        let settings = serde_json::to_value(crate::settings::Settings::default()).unwrap();
        let mut keys: Vec<_> = settings.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "after_capture",
                "check_updates",
                "close_on_copy",
                "close_on_save",
                "dock_icon",
                "editor",
                "file_pattern",
                "launch_at_login",
                "notify",
                "save_dir",
                "shortcut",
                "skip_move_prompt",
            ]
        );
    }
}

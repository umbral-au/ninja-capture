//! Settings for the shelf, the island and clipboard history. They have their
//! own file because Capture 0.2.1 and older drop what they do not know from
//! `settings.json`, or fall back to all defaults over it.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::clips;
use crate::settings::with_rollback;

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
            // Apple's go by identifier, because their names are translated.
            clipboard_skip: [
                "com.apple.Passwords",
                "com.apple.keychainaccess",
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

    /// What the clipboard history should be doing.
    pub fn history(&self) -> clips::State {
        match (self.clipboard, self.clipboard_paused) {
            (false, _) => clips::State::Off,
            (true, true) => clips::State::Paused,
            (true, false) => clips::State::On,
        }
    }

    /// These settings with only what `next` forbids the clipboard history.
    fn restricted(&self, next: &Self) -> Self {
        let mut held = self.clone();
        held.clipboard &= next.clipboard;
        held.clipboard_paused |= next.clipboard_paused;
        held.clipboard_skip.extend(next.clipboard_skip.clone());
        held.tidy()
    }

    /// What a restart undoes when these settings are in force instead of
    /// `previous` and could not be written down.
    fn unsaved(&self, previous: &Self) -> Option<&'static str> {
        if self.history() != previous.history() {
            return Some(match self.history() {
                clips::State::Off => "Clipboard history is off, but only until Capture restarts.",
                _ => "Clipboard history is paused, but only until Capture restarts.",
            });
        }
        (self.clipboard && self != previous).then_some(
            "Copies from the apps you added are not kept, but only until Capture restarts.",
        )
    }
}

/// Follow `next`. `apply` puts settings to work in this process, `bind` gives
/// the shelf its shortcut and `persist` writes the file. Both of those can
/// fail, so what `next` forbids the clipboard history comes first and stays.
/// Whatever it would allow waits until everything else has worked.
pub fn commit(
    previous: &Toolkit,
    next: &Toolkit,
    mut apply: impl FnMut(&Toolkit),
    mut bind: impl FnMut(Option<&str>) -> Result<(), String>,
    mut persist: impl FnMut(&Toolkit) -> Result<(), String>,
) -> Result<(), String> {
    // The file may have been edited by hand since it was tidied.
    let previous = &previous.clone().tidy();
    let held = previous.restricted(next);
    let restricts = held != *previous;
    if restricts {
        apply(&held);
    }
    let explain = |error: String| match held.unsaved(previous) {
        Some(unsaved) => format!("{error}. {unsaved}"),
        None => error,
    };

    let rebinds = next.shelf_shortcut != previous.shelf_shortcut;
    if let Err(refused) = bind(next.shelf_shortcut.as_deref()) {
        if rebinds {
            // The restrictions have to outlast this process all the same.
            return Err(match restricts.then(|| persist(&held)) {
                Some(Err(error)) => explain(format!("{refused}; {error}")),
                _ => refused,
            });
        }
        // It did not work before either, and the tray opens the shelf as well.
        eprintln!("axio-capture: {refused}");
    }
    if let Err(error) = persist(next) {
        let rollback = if rebinds {
            bind(previous.shelf_shortcut.as_deref())
        } else {
            Ok(())
        };
        return Err(explain(with_rollback(error, rollback)));
    }
    apply(next);
    Ok(())
}

pub fn path(app: &AppHandle) -> Result<PathBuf> {
    let settings = crate::settings::path(app)?;
    Ok(settings.with_file_name("toolkit.json"))
}

/// What the file holds. A missing one holds the defaults.
fn read(path: &Path) -> Result<Toolkit> {
    let bytes = match std::fs::read(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Toolkit::default());
        }
        bytes => bytes?,
    };
    let toolkit: Toolkit = serde_json::from_slice(&bytes)?;
    ensure!(toolkit.schema == SCHEMA, "it has schema {}", toolkit.schema);
    Ok(toolkit)
}

/// Keep a file that cannot be used under another name.
fn set_aside(path: &Path) -> Result<PathBuf> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let aside = path.with_file_name(format!("toolkit.unreadable-{seconds}.json"));
    std::fs::rename(path, &aside).with_context(|| format!("renaming {}", path.display()))?;
    Ok(aside)
}

/// The settings, and a message when the file could not be used. It is set
/// aside then, so nothing in it is lost.
pub fn load(path: &Path) -> (Toolkit, Option<String>) {
    let error = match read(path) {
        Ok(toolkit) => return (toolkit, None),
        Err(error) => error,
    };
    eprintln!("axio-capture: toolkit.json: {error:#}");
    let outcome = match set_aside(path) {
        Ok(aside) => format!("The old file is now {}", aside.display()),
        Err(error) => format!("{error:#}"),
    };
    let message = format!(
        "The settings for the shelf shortcut, the island and clipboard history could not be \
         used, so all three are off. {outcome}"
    );
    (Toolkit::default(), Some(message))
}

/// Written beside the file and then renamed, so a crash leaves the old one.
pub fn save(path: &Path, toolkit: &Toolkit) -> Result<()> {
    // One that could not be set aside when it was read is still there.
    if read(path).is_err() {
        set_aside(path)?;
    }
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
    use std::cell::{Cell, RefCell};

    use super::*;
    use crate::clips::tests::{copied, texts};

    /// The running app, with a clipboard history that has already kept a word
    /// from Mail and one from Notes.
    struct Running {
        settings: RefCell<Toolkit>,
        history: RefCell<clips::History>,
        /// The session of the watch that was running at the start.
        session: u64,
        shortcut: RefCell<Option<String>>,
        file: RefCell<Toolkit>,
        /// Shortcuts the system refuses.
        taken: &'static [&'static str],
        disk_full: Cell<bool>,
    }

    impl Running {
        fn new() -> Self {
            let settings = Toolkit {
                clipboard: true,
                shelf_shortcut: Some("Alt+F8".into()),
                ..Toolkit::default()
            };
            let mut history = clips::History::default();
            let session = history.set(clips::State::On, &settings.clipboard_skip);
            let running = Self {
                file: RefCell::new(settings.clone()),
                shortcut: RefCell::new(settings.shelf_shortcut.clone()),
                settings: RefCell::new(settings),
                history: RefCell::new(history),
                session: session.unwrap(),
                taken: &[],
                disk_full: Cell::new(false),
            };
            running.copy("from mail", "Mail");
            running.copy("from notes", "Notes");
            running
        }

        /// The shelf's shortcut is in the file, but another program has it.
        fn without_its_shortcut() -> Self {
            Self {
                shortcut: RefCell::new(None),
                taken: &["Alt+F8"],
                ..Self::new()
            }
        }

        /// Something read by the watch that ran at the start.
        fn copy(&self, text: &str, app: &str) {
            let mut history = self.history.borrow_mut();
            history.record(self.session, copied(text, app), crate::shelf::now());
        }

        fn change(&self, change: impl FnOnce(&mut Toolkit)) -> Result<(), String> {
            let previous = self.settings.borrow().clone();
            let mut next = previous.clone();
            change(&mut next);
            commit(
                &previous,
                &next.tidy(),
                |now| {
                    let mut history = self.history.borrow_mut();
                    history.set(now.history(), &now.clipboard_skip);
                    *self.settings.borrow_mut() = now.clone();
                },
                |shortcut| {
                    let mut bound = self.shortcut.borrow_mut();
                    if bound.as_deref() == shortcut {
                        return Ok(());
                    }
                    if shortcut.is_some_and(|it| self.taken.contains(&it)) {
                        return Err("shortcut taken".into());
                    }
                    *bound = shortcut.map(String::from);
                    Ok(())
                },
                |next| {
                    if self.disk_full.get() {
                        return Err("disk full".into());
                    }
                    *self.file.borrow_mut() = next.clone();
                    Ok(())
                },
            )
        }

        fn state(&self) -> clips::State {
            self.history.borrow().state()
        }

        fn kept(&self) -> Vec<String> {
            texts(&self.history.borrow())
        }
    }

    fn never_from_mail(toolkit: &mut Toolkit) {
        toolkit.clipboard_skip.push("Mail".into());
    }

    /// A pause, an off and an exclusion, each with what it must achieve.
    type Restriction = (fn(&mut Toolkit), clips::State, &'static [&'static str]);
    const RESTRICTIONS: [Restriction; 3] = [
        (
            |toolkit| toolkit.clipboard_paused = true,
            clips::State::Paused,
            &["from notes", "from mail"],
        ),
        (|toolkit| toolkit.clipboard = false, clips::State::Off, &[]),
        (never_from_mail, clips::State::On, &["from notes"]),
    ];

    fn assert_restricted(app: &Running, state: clips::State, kept: &[&str]) {
        assert_eq!(app.state(), state);
        app.copy("later from mail", "Mail");
        assert_eq!(app.kept(), kept, "{state:?}");
    }

    #[test]
    fn a_shortcut_that_is_taken_never_keeps_the_history_running() {
        for (change, state, kept) in RESTRICTIONS {
            let app = Running::without_its_shortcut();
            assert_eq!(app.change(change), Ok(()), "{state:?}");
            assert_restricted(&app, state, kept);
            assert_eq!(*app.file.borrow(), *app.settings.borrow());
        }
    }

    #[test]
    fn a_file_that_cannot_be_written_never_keeps_the_history_running() {
        for (change, state, kept) in RESTRICTIONS {
            let app = Running::new();
            app.disk_full.set(true);
            let error = app.change(change).unwrap_err();
            assert_restricted(&app, state, kept);
            assert!(error.starts_with("disk full"), "{error}");
            assert!(error.contains("until Capture restarts"), "{error}");
        }
    }

    #[test]
    fn a_new_shortcut_that_is_refused_still_lets_the_rest_be_restricted_for_good() {
        for (change, state, kept) in RESTRICTIONS {
            let app = Running {
                taken: &["Alt+F7"],
                ..Running::new()
            };
            let refused = app.change(|toolkit| {
                change(toolkit);
                toolkit.shelf_shortcut = Some("Alt+F7".into());
                toolkit.island = true;
            });
            assert_eq!(refused, Err("shortcut taken".into()), "it lasts");
            assert_restricted(&app, state, kept);
            let file = app.file.borrow();
            assert_eq!(file.history(), state);
            assert_eq!(file.shelf_shortcut.as_deref(), Some("Alt+F8"));
            assert!(!file.island, "nothing else was accepted");
        }
    }

    #[test]
    fn a_failure_never_starts_the_history_or_shortens_the_list() {
        let paused = Running::new();
        paused.change(|it| it.clipboard_paused = true).unwrap();
        paused.disk_full.set(true);
        let error = paused.change(|it| it.clipboard_paused = false);
        assert_eq!(error, Err("disk full".into()), "nothing to add");
        assert_eq!(paused.state(), clips::State::Paused);

        let off = Running::new();
        off.change(|it| it.clipboard = false).unwrap();
        off.disk_full.set(true);
        assert!(off.change(|it| it.clipboard = true).is_err());
        assert_eq!(off.state(), clips::State::Off);

        let listed = Running::new();
        listed.change(never_from_mail).unwrap();
        listed.disk_full.set(true);
        assert!(listed.change(|it| it.clipboard_skip.clear()).is_err());
        listed.copy("later from mail", "Mail");
        assert_eq!(listed.kept(), ["from notes"]);
    }

    /// The message only promises what a restart would really undo.
    #[test]
    fn a_failed_save_that_restricts_nothing_says_nothing_about_a_restart() {
        let disk_full = || Err("disk full".to_string());
        // Edited by hand, and not tidied when it was read.
        let app = Running::new();
        app.settings.borrow_mut().clipboard_skip.push(" ".into());
        app.disk_full.set(true);
        assert_eq!(app.change(|it| it.island = true), disk_full());
        // While it is off nothing is kept, with or without a longer list.
        let off = Running::new();
        off.change(|it| it.clipboard = false).unwrap();
        off.disk_full.set(true);
        assert_eq!(off.change(never_from_mail), disk_full());
    }

    #[test]
    fn a_change_that_works_is_in_force_and_in_the_file() {
        let app = Running::new();
        app.change(|toolkit| {
            toolkit.shelf_shortcut = Some("Alt+F7".into());
            toolkit.clipboard_paused = true;
            toolkit.island = true;
        })
        .unwrap();
        assert_eq!(app.state(), clips::State::Paused);
        assert_eq!(app.shortcut.borrow().as_deref(), Some("Alt+F7"));
        assert!(app.settings.borrow().island);
        assert_eq!(*app.file.borrow(), *app.settings.borrow());
    }

    #[test]
    fn a_shortcut_goes_back_when_the_file_cannot_be_written() {
        let app = Running::new();
        app.disk_full.set(true);
        let error = app.change(|it| it.shelf_shortcut = Some("Alt+F7".into()));
        assert_eq!(error, Err("disk full".into()));
        assert_eq!(app.shortcut.borrow().as_deref(), Some("Alt+F8"));
    }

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

    /// A folder stands in for a file the system refuses to read.
    #[test]
    fn a_file_that_cannot_be_read_is_set_aside_before_saving_replaces_it() {
        let folder = Folder::new();
        std::fs::create_dir(folder.file()).unwrap();
        let (toolkit, problem) = load(&folder.file());
        assert_eq!(toolkit, Toolkit::default());
        let names = folder.names();
        assert_eq!(names.len(), 1);
        assert_ne!(names[0], "toolkit.json");
        assert!(problem.unwrap().contains(&names[0]));
        save(&folder.file(), &toolkit).unwrap();
        assert!(folder.0.join(&names[0]).exists());
    }

    /// Another program may hold it for a moment, or the folder is read-only.
    #[cfg(unix)]
    #[test]
    fn a_file_that_could_not_be_set_aside_is_not_replaced_later_either() {
        use std::os::unix::fs::PermissionsExt;
        let allow = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let folder = Folder::new();
        std::fs::write(folder.file(), "from a newer version").unwrap();
        allow(&folder.0, 0o500);
        let (toolkit, problem) = load(&folder.file());
        let refused = save(&folder.file(), &toolkit).is_err();
        allow(&folder.0, 0o700);
        assert!(problem.is_some() && refused);
        assert_eq!(folder.names(), ["toolkit.json"]);

        save(&folder.file(), &toolkit).unwrap();
        let names = folder.names();
        assert_eq!(names.len(), 2, "{names:?}");
        let kept = std::fs::read_to_string(folder.0.join(&names[1])).unwrap();
        assert_eq!(kept, "from a newer version");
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
    /// file must hold exactly what that version knows, values included.
    #[test]
    fn capture_0_2_1_still_reads_the_settings_file() {
        use crate::settings::{AfterCapture, DockIcon, Settings};

        assert_eq!(
            serde_json::to_value(Settings::default()).unwrap(),
            serde_json::json!({
                "after_capture": "edit",
                "close_on_copy": true,
                "close_on_save": false,
                "save_dir": null,
                "file_pattern": "capture-%datetime%",
                "shortcut": "CmdOrCtrl+Shift+2",
                "launch_at_login": false,
                "notify": true,
                "dock_icon": "never",
                "check_updates": true,
                "skip_move_prompt": false,
                "editor": { "tool": "arrow", "color": "#ff3b30", "width": 4 },
            })
        );
        // A choice added to either belongs in `toolkit.json`, so there is no
        // catch-all here.
        let after = |choice: AfterCapture| match choice {
            AfterCapture::Edit => "edit",
            AfterCapture::Copy => "copy",
            AfterCapture::Save => "save",
            AfterCapture::CopySave => "copy-save",
        };
        for choice in [
            AfterCapture::Edit,
            AfterCapture::Copy,
            AfterCapture::Save,
            AfterCapture::CopySave,
        ] {
            assert_eq!(serde_json::to_value(choice).unwrap(), after(choice));
        }
        let dock = |choice: DockIcon| match choice {
            DockIcon::Always => "always",
            DockIcon::WhileEditorOpen => "while-editor-open",
            DockIcon::Never => "never",
        };
        for choice in [DockIcon::Always, DockIcon::WhileEditorOpen, DockIcon::Never] {
            assert_eq!(serde_json::to_value(choice).unwrap(), dock(choice));
        }
    }
}

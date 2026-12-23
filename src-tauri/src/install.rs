//! First-launch hygiene on macOS: an app run from a disk image, the Downloads
//! folder or a build directory is a second copy waiting to happen, and the
//! updater replaces whichever copy is running. Offer to move it into
//! `/Applications` once, replacing what is there only after the new copy is
//! complete. A quarantined copy runs from a translocation mount of itself;
//! it is judged by where it was launched from.

#[cfg(target_os = "macos")]
pub fn offer_move_to_applications(app: &tauri::AppHandle) {
    use std::path::{Path, PathBuf};

    use tauri::Manager;
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

    use crate::discard::{self, Outcome};
    use crate::ending::{self, Installed, Task};

    if cfg!(debug_assertions) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // <bundle>.app/Contents/MacOS/<exe>
    let Some(bundle) = exe.ancestors().nth(3).map(Path::to_path_buf) else {
        return;
    };
    if bundle.extension().and_then(|e| e.to_str()) != Some("app") {
        return;
    }
    let applications = PathBuf::from("/Applications");
    let name = bundle
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Axio Capture.app".into());
    let target = applications.join(&name);
    let folders: Vec<PathBuf> = std::iter::once(applications)
        .chain(dirs::home_dir().map(|h| h.join("Applications")))
        .collect();
    let origin = translocation_origin(&bundle);
    let Some(source) = bundle::move_source(&bundle, origin.as_deref(), target.exists(), &folders)
    else {
        return;
    };
    let state = app.state::<crate::state::AppState>();
    if state.settings().skip_move_prompt {
        return;
    }

    let from = source
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let existing = if target.exists() {
        " The copy already there will be replaced."
    } else {
        ""
    };
    state.selection.wait();
    let ok = app
        .dialog()
        .message(format!(
            "Axio Capture is running from {from}.\n\nMove it to the Applications folder so there is one copy to update?{existing}"
        ))
        .title("Move to Applications?")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Move".into(),
            "Keep here".into(),
        ))
        .blocking_show();
    if !ok {
        let mut settings = state.settings();
        settings.skip_move_prompt = true;
        if let Err(error) = crate::settings::save(app, &settings) {
            eprintln!("axio-capture: settings: {error:#}");
        }
        *state.settings.lock().expect("settings lock") = settings;
        return;
    }

    let claim = match state.endings.claim(Task::Move) {
        Ok(claim) => claim,
        Err(blocker) => return ending::explain(app, blocker),
    };
    let installed = Installed::Move { to: target.clone() };
    let moved = ending::install(
        &state,
        claim,
        || Ok::<_, String>(()),
        |stage| discard::ask(app, bundle::discard_prompt(stage, &installed)),
        |()| {
            bundle::replace(&source, &target, ditto)?;
            Ok(installed.clone())
        },
    );
    match moved {
        Ok(Outcome::Finished) => ending::finish(app),
        Ok(Outcome::Declined | Outcome::Kept) => {}
        Err(message) => {
            state.selection.wait();
            fail(app, &message);
        }
    }
}

/// `ditto` copies a bundle faithfully (resource forks, symlinks, permissions).
#[cfg(target_os = "macos")]
fn ditto(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    match std::process::Command::new("ditto")
        .arg(from)
        .arg(to)
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("ditto exited with {status}")),
        Err(error) => Err(format!("could not run ditto: {error}")),
    }
}

/// Where a translocated copy really lives, when macOS will say.
#[cfg(target_os = "macos")]
fn translocation_origin(bundle: &std::path::Path) -> Option<std::path::PathBuf> {
    if !bundle::is_translocated(bundle) {
        return None;
    }
    let output = std::process::Command::new("df")
        .arg("-P")
        .arg(bundle)
        .output()
        .ok()?;
    let mounted_from = bundle::mount_source(&String::from_utf8_lossy(&output.stdout))?;
    bundle::translocated_from(bundle, &mounted_from).filter(|origin| origin.exists())
}

#[cfg(target_os = "macos")]
fn fail(app: &tauri::AppHandle, message: &str) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    eprintln!("axio-capture: move to Applications: {message}");
    app.dialog()
        .message(format!("The app could not be moved.\n\n{message}"))
        .title("Move failed")
        .kind(MessageDialogKind::Error)
        .blocking_show();
}

#[cfg(not(target_os = "macos"))]
pub fn offer_move_to_applications(_app: &tauri::AppHandle) {}

/// Whether the updater can replace the running copy.
#[cfg(target_os = "macos")]
pub fn can_update_in_place() -> bool {
    std::env::current_exe().map_or(true, |exe| bundle::can_update_in_place(&exe))
}

#[cfg(not(target_os = "macos"))]
pub fn can_update_in_place() -> bool {
    true
}

#[cfg(any(target_os = "macos", test))]
mod bundle {
    use std::path::{Path, PathBuf};

    use crate::discard::{Prompt, Stage};
    use crate::ending::Installed;

    pub fn discard_prompt(stage: Stage, installed: &Installed) -> Prompt {
        match stage {
            Stage::Before => Prompt {
                title: "Save your capture before moving?",
                message: "Moving relaunches Axio Capture and discards your current capture and \
                          its annotations, which are kept only in memory.\n\n\
                          Choose Later to copy or save the capture first. Axio Capture offers \
                          the move again the next time you open it. If you have already saved \
                          it, discard it and move."
                    .into(),
                proceed: "Discard and move",
            },
            Stage::After => installed.discard_prompt(),
        }
    }

    /// The bundle a translocated app was launched from. macOS runs a
    /// quarantined app from a read-only mount of it under `AppTranslocation`;
    /// `mounted_from` is that mount's source, reported either as the bundle
    /// or as the folder holding it.
    pub fn translocated_from(bundle: &Path, mounted_from: &Path) -> Option<PathBuf> {
        if !is_translocated(bundle) {
            return None;
        }
        let name = bundle.file_name()?;
        Some(if mounted_from.file_name() == Some(name) {
            mounted_from.to_path_buf()
        } else {
            mounted_from.join(name)
        })
    }

    pub fn is_translocated(bundle: &Path) -> bool {
        bundle
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation")
    }

    /// The updater replaces the bundle at the path it runs from. For a
    /// translocated copy that is a read-only mount, so an update can only fail.
    pub fn can_update_in_place(running: &Path) -> bool {
        !is_translocated(running)
    }

    /// The `Filesystem` column of `df -P <path>`, which may contain spaces.
    pub fn mount_source(df_output: &str) -> Option<PathBuf> {
        let fields: Vec<&str> = df_output.lines().nth(1)?.split_whitespace().collect();
        let number = |field: &&str| field.bytes().all(|byte| byte.is_ascii_digit());
        let end = (1..fields.len().saturating_sub(4))
            .find(|&at| fields[at..at + 3].iter().all(number) && fields[at + 3].ends_with('%'))?;
        Some(PathBuf::from(fields[..end].join(" ")))
    }

    /// The copy to move into the Applications folder, or `None` when the
    /// running copy is already installed or cannot be told apart from the
    /// installed one.
    pub fn move_source(
        bundle: &Path,
        origin: Option<&Path>,
        target_exists: bool,
        folders: &[PathBuf],
    ) -> Option<PathBuf> {
        let real = match origin {
            Some(origin) => origin,
            None if is_translocated(bundle) && target_exists => return None,
            None => bundle,
        };
        if folders.iter().any(|folder| real.starts_with(folder)) {
            return None;
        }
        Some(real.to_path_buf())
    }

    /// Put a copy of `source` at `target`. The copy is made beside the target
    /// first and swapped in only once complete, so a failure at any point
    /// leaves the bundle that was at `target` in place.
    pub fn replace(
        source: &Path,
        target: &Path,
        copy: impl FnOnce(&Path, &Path) -> Result<(), String>,
    ) -> Result<(), String> {
        replace_using(source, target, copy, |from, to| std::fs::rename(from, to))
    }

    /// `rename` is a parameter so that a test can make the rollback fail.
    fn replace_using(
        source: &Path,
        target: &Path,
        copy: impl FnOnce(&Path, &Path) -> Result<(), String>,
        rename: impl Fn(&Path, &Path) -> std::io::Result<()>,
    ) -> Result<(), String> {
        let (Some(folder), Some(name)) = (target.parent(), target.file_name()) else {
            return Err(format!("{} is not a bundle path", target.display()));
        };
        let name = name.to_string_lossy();
        let incoming = folder.join(format!(".{name}.incoming"));
        let previous = folder.join(format!(".{name}.previous"));
        let describe = |what: &str, path: &Path, error: std::io::Error| {
            format!("could not {what} {}: {error}", path.display())
        };

        // An interrupted earlier move may have set the installed copy aside.
        if previous.symlink_metadata().is_ok() {
            if target.symlink_metadata().is_ok() {
                remove(&previous).map_err(|error| describe("clear", &previous, error))?;
            } else {
                rename(&previous, target).map_err(|error| stranded(&previous, &name, error))?;
            }
        }
        if let (Ok(from), Ok(to)) = (source.canonicalize(), target.canonicalize()) {
            if from == to {
                return Err(format!("{} is already in place", target.display()));
            }
        }
        remove(&incoming).map_err(|error| describe("clear", &incoming, error))?;

        if let Err(message) = copy(source, &incoming) {
            let _ = remove(&incoming);
            return Err(message);
        }
        let installed = target.symlink_metadata().is_ok();
        if installed {
            if let Err(error) = rename(target, &previous) {
                let _ = remove(&incoming);
                return Err(describe("replace", target, error));
            }
        }
        if let Err(error) = rename(&incoming, target) {
            let mut message = describe("install", target, error);
            if installed {
                if let Err(error) = rename(&previous, target) {
                    message = format!("{message}\n\n{}", stranded(&previous, &name, error));
                }
            }
            let _ = remove(&incoming);
            return Err(message);
        }
        if installed {
            if let Err(error) = remove(&previous) {
                eprintln!("axio-capture: {}", describe("clear", &previous, error));
            }
        }
        Ok(())
    }

    /// The installed copy is set aside under a name Finder hides, and could
    /// not be put back.
    fn stranded(previous: &Path, name: &str, error: std::io::Error) -> String {
        format!(
            "The installed copy could not be put back: {error}. It is still at {}.\n\n\
             To recover it, open that folder in Finder, press Command-Shift-Period to show \
             hidden files and rename it to \u{201c}{name}\u{201d}.",
            previous.display()
        )
    }

    fn remove(path: &Path) -> std::io::Result<()> {
        match path.symlink_metadata() {
            Ok(found) if found.is_dir() => std::fs::remove_dir_all(path),
            Ok(_) => std::fs::remove_file(path),
            Err(_) => Ok(()),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        struct Scratch(PathBuf);

        impl Scratch {
            fn new() -> Self {
                let dir = std::env::temp_dir()
                    .join(format!("axio-install-{}", crate::naming::random_suffix()));
                std::fs::create_dir_all(dir.join("Applications")).unwrap();
                Self(dir)
            }

            /// A stand-in bundle whose executable holds `version`.
            fn bundle(&self, parent: &str, version: &str) -> PathBuf {
                let bundle = self.0.join(parent).join("Axio Capture.app");
                std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
                std::fs::write(bundle.join("Contents/MacOS/axio-capture"), version).unwrap();
                bundle
            }

            /// Joined one part at a time, so its text matches on Windows too.
            fn in_applications(&self, name: &str) -> PathBuf {
                self.0.join("Applications").join(name)
            }

            fn applications(&self) -> Vec<String> {
                let mut names: Vec<String> = std::fs::read_dir(self.0.join("Applications"))
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                names
            }
        }

        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        fn version(bundle: &Path) -> String {
            std::fs::read_to_string(bundle.join("Contents/MacOS/axio-capture")).unwrap()
        }

        fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
            std::fs::create_dir_all(to).map_err(|error| error.to_string())?;
            for entry in std::fs::read_dir(from).map_err(|error| error.to_string())? {
                let entry = entry.map_err(|error| error.to_string())?;
                let to = to.join(entry.file_name());
                if entry.path().is_dir() {
                    copy_tree(&entry.path(), &to)?;
                } else {
                    std::fs::copy(entry.path(), to).map_err(|error| error.to_string())?;
                }
            }
            Ok(())
        }

        #[test]
        fn a_successful_move_replaces_the_installed_copy_and_leaves_nothing_else() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.bundle("Applications", "old");

            replace(&source, &target, copy_tree).unwrap();

            assert_eq!(version(&target), "new");
            assert_eq!(version(&source), "new");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        #[cfg(target_os = "macos")]
        #[test]
        fn ditto_replaces_the_installed_copy_and_keeps_it_when_the_source_is_missing() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.bundle("Applications", "old");

            let missing = scratch.0.join("Downloads").join("Gone.app");
            assert!(replace(&missing, &target, crate::install::ditto).is_err());
            assert_eq!(version(&target), "old");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);

            replace(&source, &target, crate::install::ditto).unwrap();
            assert_eq!(version(&target), "new");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        /// Clearing the flag would bypass Gatekeeper on the user's behalf.
        #[cfg(target_os = "macos")]
        #[test]
        fn a_move_keeps_the_quarantine_flag() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.in_applications("Axio Capture.app");
            let flag = |arguments: &[&str], bundle: &Path| {
                std::process::Command::new("/usr/bin/xattr")
                    .args(arguments)
                    .arg(bundle)
                    .status()
                    .unwrap()
                    .success()
            };
            let name = "com.apple.quarantine";
            assert!(flag(&["-w", name, "0083;00000000;Test;"], &source));

            replace(&source, &target, crate::install::ditto).unwrap();

            assert!(flag(&["-p", name], &target));
        }

        #[test]
        fn a_move_into_an_empty_folder_installs_the_copy() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.in_applications("Axio Capture.app");

            replace(&source, &target, copy_tree).unwrap();

            assert_eq!(version(&target), "new");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        #[test]
        fn a_failed_copy_leaves_the_installed_copy_untouched() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.bundle("Applications", "old");

            let result = replace(&source, &target, |from, to| {
                // Fail the way an interrupted `ditto` does: part of the copy written.
                std::fs::create_dir_all(to.join("Contents")).unwrap();
                std::fs::copy(
                    from.join("Contents/MacOS/axio-capture"),
                    to.join("Contents/partial"),
                )
                .unwrap();
                Err("ditto exited with exit status: 1".into())
            });

            assert_eq!(result.unwrap_err(), "ditto exited with exit status: 1");
            assert_eq!(version(&target), "old");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        /// The defect in 0.1.1 and 0.2.0: a quarantined copy in Applications runs
        /// from a translocation mount of itself, so removing the installed copy
        /// first removed the source of the copy as well.
        #[test]
        fn a_source_that_vanishes_with_the_installed_copy_does_not_take_it_along() {
            let scratch = Scratch::new();
            let target = scratch.bundle("Applications", "old");
            let mirror = scratch.0.join("Translocated").join("Axio Capture.app");

            let result = replace(&mirror, &target, |_, to| {
                // The mirror has content only while the installed copy exists.
                if target.exists() {
                    copy_tree(&target, to)
                } else {
                    Err("ditto exited with exit status: 1".into())
                }
            });

            assert!(result.is_ok(), "{result:?}");
            assert_eq!(version(&target), "old");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        #[test]
        fn leftovers_of_an_interrupted_move_are_cleared() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.bundle("Applications", "old");
            let incoming = scratch.in_applications(".Axio Capture.app.incoming");
            std::fs::create_dir_all(incoming.join("x")).unwrap();

            replace(&source, &target, copy_tree).unwrap();

            assert_eq!(version(&target), "new");
            assert!(!target.join("x").exists());
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        #[test]
        fn a_swap_that_fails_puts_the_installed_copy_back() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.bundle("Applications", "old");

            // The copy claims success but wrote nothing to swap in.
            let result = replace(&source, &target, |_, _| Ok(()));

            assert!(result.is_err());
            assert_eq!(version(&target), "old");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        #[test]
        fn a_failed_rollback_says_where_the_installed_copy_is_and_can_be_retried() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.bundle("Applications", "old");
            let previous = scratch.in_applications(".Axio Capture.app.previous");

            let message = replace_using(&source, &target, copy_tree, |from, to| {
                if to == target {
                    return Err(std::io::ErrorKind::PermissionDenied.into());
                }
                std::fs::rename(from, to)
            })
            .unwrap_err();

            assert!(
                message.contains(&previous.display().to_string()),
                "{message}"
            );
            assert!(message.contains("rename it to"), "{message}");
            assert_eq!(version(&previous), "old");
            assert_eq!(scratch.applications(), [".Axio Capture.app.previous"]);

            replace(&source, &target, copy_tree).unwrap();
            assert_eq!(version(&target), "new");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        #[test]
        fn a_copy_an_earlier_move_set_aside_is_reported_when_it_cannot_be_restored() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let previous = scratch.in_applications(".Axio Capture.app.previous");
            let target = scratch.bundle("Applications", "old");
            std::fs::rename(&target, &previous).unwrap();

            let message = replace_using(
                &source,
                &target,
                |_, _| panic!("nothing may be copied before the restore"),
                |_, _| Err(std::io::ErrorKind::PermissionDenied.into()),
            )
            .unwrap_err();

            assert!(
                message.contains(&previous.display().to_string()),
                "{message}"
            );
            assert_eq!(version(&previous), "old");
        }

        #[test]
        fn an_installed_copy_set_aside_by_an_interrupted_move_is_restored() {
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.bundle("Applications", "old");
            let previous = scratch.in_applications(".Axio Capture.app.previous");
            std::fs::rename(&target, &previous).unwrap();

            let result = replace(&source, &target, |_, _| Err("no space".into()));

            assert!(result.is_err());
            assert_eq!(version(&target), "old");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        #[test]
        fn moving_a_bundle_onto_itself_is_refused_and_harmless() {
            let scratch = Scratch::new();
            let target = scratch.bundle("Applications", "old");

            assert!(replace(&target, &target, copy_tree).is_err());
            assert_eq!(version(&target), "old");
        }

        #[test]
        fn keeping_an_open_capture_leaves_the_installed_copy_alone() {
            use crate::discard::Outcome;
            use crate::ending::{Task, install};
            use crate::state::{AppState, Capture};
            let scratch = Scratch::new();
            let source = scratch.bundle("Downloads", "new");
            let target = scratch.bundle("Applications", "old");
            let installed = Installed::Move { to: target.clone() };
            let state = AppState::default();
            *state.capture.lock().unwrap() = Some(Capture::new(vec![1]));

            let outcome = install(
                &state,
                state.endings.claim(Task::Move).unwrap(),
                || Ok::<_, String>(()),
                |stage| {
                    let prompt = discard_prompt(stage, &installed);
                    assert!(prompt.message.contains("Choose Later to copy or save"));
                    false
                },
                |()| {
                    replace(&source, &target, copy_tree)?;
                    Ok(installed.clone())
                },
            );

            assert_eq!(outcome, Ok(Outcome::Declined));
            assert_eq!(version(&target), "old");
            assert_eq!(scratch.applications(), ["Axio Capture.app"]);
        }

        #[test]
        fn a_translocated_copy_resolves_to_the_bundle_it_was_launched_from() {
            let running =
                Path::new("/private/var/folders/ab/T/AppTranslocation/0A1B/d/Axio Capture.app");
            // macOS has reported the mount source both as the bundle and as its folder.
            for mounted in ["/Applications/Axio Capture.app", "/Applications"] {
                assert_eq!(
                    translocated_from(running, Path::new(mounted)),
                    Some(PathBuf::from("/Applications/Axio Capture.app")),
                );
            }
            assert_eq!(
                translocated_from(
                    Path::new("/Users/a/Downloads/Axio Capture.app"),
                    Path::new("/dev/disk3s5"),
                ),
                None,
            );
        }

        #[test]
        fn only_a_copy_macos_has_not_translocated_can_update_in_place() {
            assert!(!can_update_in_place(Path::new(
                "/private/var/folders/ab/T/AppTranslocation/0A1B/d/Axio Capture.app/Contents/MacOS/axio-capture"
            )));
            assert!(can_update_in_place(Path::new(
                "/Applications/Axio Capture.app/Contents/MacOS/axio-capture"
            )));
        }

        #[test]
        fn the_mount_source_is_read_from_df_output_even_with_spaces() {
            let output = "Filesystem                      512-blocks      Used Available Capacity  Mounted on\n\
                          /Applications/Axio Capture.app   965595304 612345678 353249626    64%    /private/var/folders/ab/T/AppTranslocation/0A1B\n";
            assert_eq!(
                mount_source(output),
                Some(PathBuf::from("/Applications/Axio Capture.app")),
            );
            assert_eq!(mount_source("Filesystem\n"), None);
        }

        #[test]
        fn only_a_copy_outside_the_application_folders_is_offered_a_move() {
            let folders = [
                PathBuf::from("/Applications"),
                PathBuf::from("/Users/a/Applications"),
            ];
            let translocated =
                Path::new("/private/var/folders/ab/T/AppTranslocation/0A1B/d/Axio Capture.app");
            let installed = Path::new("/Applications/Axio Capture.app");
            let downloaded = Path::new("/Users/a/Downloads/Axio Capture.app");

            assert_eq!(move_source(installed, None, false, &folders), None);
            assert_eq!(
                move_source(downloaded, None, true, &folders),
                Some(downloaded.to_path_buf()),
            );
            // Quarantined and launched from Applications: already installed.
            assert_eq!(
                move_source(translocated, Some(installed), true, &folders),
                None
            );
            // Quarantined and launched from Downloads: move the real copy.
            assert_eq!(
                move_source(translocated, Some(downloaded), true, &folders),
                Some(downloaded.to_path_buf()),
            );
            // Translocated with the origin unknown: never risk an installed copy.
            assert_eq!(move_source(translocated, None, true, &folders), None);
            assert_eq!(
                move_source(translocated, None, false, &folders),
                Some(translocated.to_path_buf()),
            );
        }
    }
}

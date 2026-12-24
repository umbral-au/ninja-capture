//! Writing whole files. A full disk or a pulled drive leaves neither half a
//! file nor a damaged old one, unless the folder lets nothing be swapped in.

use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Result, Write};
use std::path::Path;

/// Write a file that must not exist yet, and never follow a link.
pub fn create(path: &Path, bytes: &[u8]) -> Result<()> {
    create_with(path, false, |file| file.write_all(bytes), sync)
}

/// Write a file, or replace the one that is there once the new one is whole.
pub fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    replace_with(path, |file| file.write_all(bytes))
}

fn create_with(
    path: &Path,
    private: bool,
    write: impl FnOnce(&mut File) -> Result<()>,
    sync: impl FnOnce(&File) -> Result<()>,
) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options.open(path)?;
    let written = write(&mut file).and_then(|()| sync(&file));
    drop(file);
    // The name is ours; leave nothing half-written under it.
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(path);
    })
}

fn replace_with(path: &Path, mut write: impl FnMut(&mut File) -> Result<()>) -> Result<()> {
    // Renaming onto a link would replace the link and not the file behind it.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // A rename does not ask whether the old file may be written, so ask here.
    let open = || OpenOptions::new().write(true).open(path);
    let permissions = match open().and_then(|old| old.metadata()) {
        Ok(old) => old.permissions(),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return create_with(path, false, write, sync);
        }
        Err(error) => return Err(error),
    };
    let name = format!(".axio-capture-{}.new", crate::naming::random_suffix());
    let fresh = path.with_file_name(name);
    let swapped = create_with(&fresh, true, &mut write, sync).and_then(|()| {
        // Some drives have no permissions to set. Until then only the owner
        // can read the new file, so a failure shows it to nobody.
        let _ = std::fs::set_permissions(&fresh, permissions);
        std::fs::rename(&fresh, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&fresh);
        })
    });
    match swapped {
        // The folder takes no other file or keeps the old one in place, so
        // there is only the direct way.
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            let mut old = open()?;
            old.set_len(0)?;
            write(&mut old)?;
            sync(&old)
        }
        answer => answer,
    }
}

/// What a drive answers when it cannot sync at all: no such call, argument,
/// operation or device function. `ErrorKind` has no name for most of these.
const NO_SYNC: &[i32] = if cfg!(windows) {
    &[1, 50]
} else if cfg!(target_os = "macos") {
    &[19, 22, 25, 45, 78, 102]
} else {
    &[19, 22, 25, 38, 95]
};

/// Wait until the drive has the file. Not every network drive can say so, and
/// then the file is as safe as it gets.
fn sync(file: &File) -> Result<()> {
    settle(file.sync_all(), || plain_sync(file))
}

fn settle(full: Result<()>, plain: impl FnOnce() -> Result<()>) -> Result<()> {
    let refused = |error: &Error| {
        let code = error.raw_os_error();
        code.is_some_and(|code| NO_SYNC.contains(&code))
    };
    match full {
        Err(error) if refused(&error) => match plain() {
            Err(error) if refused(&error) => Ok(()),
            answer => answer,
        },
        answer => answer,
    }
}

/// On a Mac `sync_all` also has the drive empty its own cache, which is the
/// part that network drives refuse. This leaves that out.
#[cfg(target_os = "macos")]
fn plain_sync(file: &File) -> Result<()> {
    use std::os::fd::AsRawFd;

    unsafe extern "C" {
        fn fsync(file: std::ffi::c_int) -> std::ffi::c_int;
    }
    // SAFETY: the descriptor stays open for as long as `file` is borrowed.
    match unsafe { fsync(file.as_raw_fd()) } {
        0 => Ok(()),
        _ => Err(Error::last_os_error()),
    }
}

/// Elsewhere `sync_all` already was the plain one.
#[cfg(not(target_os = "macos"))]
fn plain_sync(_: &File) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let name = format!("axio-disk-{}", crate::naming::random_suffix());
            let folder = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn names(&self) -> Vec<String> {
            let entries = std::fs::read_dir(&self.0).unwrap();
            entries
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// What a full disk does: some of it arrives, then the write fails.
    fn runs_out(file: &mut File) -> Result<()> {
        file.write_all(b"ha")?;
        Err(std::io::ErrorKind::StorageFull.into())
    }

    fn whole(file: &mut File) -> Result<()> {
        file.write_all(b"whole")
    }

    #[test]
    fn a_full_disk_keeps_the_file_that_was_to_be_replaced() {
        let folder = Folder::new();
        let path = folder.0.join("shot.png");
        std::fs::write(&path, "old").unwrap();
        let error = replace_with(&path, runs_out).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::StorageFull);
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(folder.names(), ["shot.png"]);
    }

    #[test]
    fn a_full_disk_leaves_no_half_written_new_file() {
        let folder = Folder::new();
        let path = folder.0.join("shot.png");
        assert!(create_with(&path, false, runs_out, sync).is_err());
        assert!(replace_with(&path, runs_out).is_err());
        assert!(folder.names().is_empty(), "{:?}", folder.names());
        create(&path, b"whole").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"whole");
    }

    /// Some disks only notice that they are full when the file is synced.
    #[test]
    fn a_file_that_could_not_be_synced_does_not_stay() {
        let folder = Folder::new();
        let path = folder.0.join("shot.png");
        let full = |_: &File| Err(std::io::ErrorKind::StorageFull.into());
        let error = create_with(&path, false, whole, full).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::StorageFull);
        assert!(folder.names().is_empty());
    }

    /// A Mac asks the drive itself to finish, which some network drives
    /// refuse. `/dev/null` refuses it in the same way.
    #[cfg(unix)]
    #[test]
    fn a_drive_that_cannot_sync_still_takes_the_file() {
        let file = OpenOptions::new().write(true).open("/dev/null").unwrap();
        assert!(file.sync_all().is_err(), "this test needs a refusal");
        sync(&file).unwrap();
    }

    #[test]
    fn only_a_refusal_to_sync_is_forgiven() {
        let error = |code| Err(std::io::Error::from_raw_os_error(code));
        for code in NO_SYNC {
            assert!(settle(error(*code), || Ok(())).is_ok(), "{code}");
            assert!(settle(error(*code), || error(*code)).is_ok(), "{code}");
            let full = settle(error(*code), || Err(std::io::ErrorKind::StorageFull.into()));
            assert!(full.is_err(), "the plain sync found a full disk");
        }
        // No space left, and a failing drive. Asking again could hide either.
        let real: &[i32] = if cfg!(windows) {
            &[112, 1117]
        } else {
            &[28, 5]
        };
        for code in real {
            let again = || panic!("not a refusal");
            assert!(settle(error(*code), again).is_err(), "{code}");
        }
    }

    #[test]
    fn create_never_touches_a_file_that_is_there() {
        let folder = Folder::new();
        let path = folder.0.join("shot.png");
        std::fs::write(&path, "old").unwrap();
        let error = create(&path, b"new").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
    }

    #[test]
    fn replace_leaves_only_the_new_file() {
        let folder = Folder::new();
        // As long as a name may be, so there is no room to add to it.
        let path = folder.0.join(format!("{}.png", "s".repeat(251)));
        for content in [b"one", b"two"] {
            replace(&path, content).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), content);
            assert_eq!(folder.names().len(), 1);
        }
    }

    /// A second name for the old file still shows it, so nothing was written
    /// into it.
    #[test]
    fn replace_never_writes_into_the_old_file() {
        let folder = Folder::new();
        let (path, other) = (folder.0.join("shot.png"), folder.0.join("other.png"));
        std::fs::write(&path, "old").unwrap();
        std::fs::hard_link(&path, &other).unwrap();
        replace(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::read(&other).unwrap(), b"old");
    }

    #[test]
    fn what_a_crash_left_behind_does_not_block_a_save() {
        let folder = Folder::new();
        let path = folder.0.join("shot.png");
        let left = format!(".shot.png.{}.new", std::process::id());
        std::fs::write(folder.0.join(left), "half").unwrap();
        replace(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn a_read_only_file_is_refused() {
        let folder = Folder::new();
        let path = folder.0.join("shot.png");
        std::fs::write(&path, "old").unwrap();
        let writable = std::fs::metadata(&path).unwrap().permissions();
        let mut locked = writable.clone();
        locked.set_readonly(true);
        std::fs::set_permissions(&path, locked).unwrap();
        let error = replace(&path, b"new").unwrap_err();
        std::fs::set_permissions(&path, writable).unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(folder.names(), ["shot.png"]);
    }

    #[cfg(unix)]
    mod unix {
        use std::os::unix::fs::{PermissionsExt, symlink};

        use super::*;

        fn mode(path: &Path) -> u32 {
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777
        }

        fn set_mode(path: &Path, mode: u32) {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        }

        #[test]
        fn replace_keeps_a_link_and_who_may_read_the_file() {
            let folder = Folder::new();
            let (real, link) = (folder.0.join("real.json"), folder.0.join("settings.json"));
            std::fs::write(&real, "old").unwrap();
            symlink(&real, &link).unwrap();
            for kept in [0o600, 0o644, 0o664] {
                set_mode(&real, kept);
                replace(&link, b"new").unwrap();
                assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
                assert_eq!(std::fs::read(&real).unwrap(), b"new");
                assert_eq!(mode(&real), kept);
            }
        }

        #[test]
        fn nobody_else_can_read_a_private_file_while_it_is_replaced() {
            let folder = Folder::new();
            let path = folder.0.join("private.png");
            std::fs::write(&path, "old").unwrap();
            set_mode(&path, 0o600);
            let mut seen = Vec::new();
            replace_with(&path, |file| {
                seen.push(file.metadata()?.permissions().mode() & 0o777);
                file.write_all(b"new")
            })
            .unwrap();
            assert_eq!(seen, [0o600]);
        }

        #[test]
        fn a_folder_without_room_for_another_file_still_takes_the_new_picture() {
            let folder = Folder::new();
            let path = folder.0.join("shot.png");
            std::fs::write(&path, "the old picture").unwrap();
            set_mode(&folder.0, 0o500);
            let replaced = replace(&path, b"new");
            let refused = create(&folder.0.join("other.png"), b"new");
            set_mode(&folder.0, 0o700);
            replaced.unwrap();
            assert!(refused.is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"new");
        }
    }
}

//! Writing whole files. A full disk or a pulled drive leaves neither half a
//! file nor a damaged old one.

use std::fs::{File, OpenOptions};
use std::io::{Result, Write};
use std::path::Path;

/// Write a file that must not exist yet, and never follow a link.
pub fn create(path: &Path, bytes: &[u8]) -> Result<()> {
    create_with(path, |file| file.write_all(bytes))
}

/// Write a file, or replace the one that is there once the new one is whole.
pub fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    replace_with(path, |file| file.write_all(bytes))
}

fn create_with(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let written = write(&mut file).and_then(|()| file.sync_all());
    drop(file);
    // The name is ours; leave nothing half-written under it.
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(path);
    })
}

fn replace_with(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    // Renaming onto a link would replace the link and not the file behind it.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let fresh = path.with_file_name(format!(".{name}.{}.new", std::process::id()));
    create_with(&fresh, write)?;
    let old = std::fs::metadata(path);
    old.map_or(Ok(()), |old| {
        std::fs::set_permissions(&fresh, old.permissions())
    })
    .and_then(|()| std::fs::rename(&fresh, path))
    .inspect_err(|_| {
        let _ = std::fs::remove_file(&fresh);
    })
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
        assert!(create_with(&path, runs_out).is_err());
        assert!(replace_with(&path, runs_out).is_err());
        assert!(folder.names().is_empty(), "{:?}", folder.names());
        create(&path, b"whole").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"whole");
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
        let path = folder.0.join("shot.png");
        for content in [b"one", b"two"] {
            replace(&path, content).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), content);
            assert_eq!(folder.names(), ["shot.png"]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn replace_keeps_a_link_and_who_may_read_the_file() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = Folder::new();
        let (real, link) = (folder.0.join("real.json"), folder.0.join("settings.json"));
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&real, &link).unwrap();
        replace(&link, b"new").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

//! Portable attachment: only the final annotated PNG and explicit metadata.
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

pub fn export(png: &[u8], directory: &Path) -> Result<PathBuf> {
    ensure!(
        png.len() <= 32 * 1024 * 1024 && png.starts_with(b"\x89PNG\r\n\x1a\n"),
        "expected a PNG under 32 MiB"
    );
    let (width, height) = crate::export::png_dimensions(png);
    ensure!(width > 0 && height > 0, "invalid image dimensions");
    let digest = format!("{:x}", Sha256::digest(png));
    std::fs::create_dir_all(directory)?;
    let file = format!("{digest}.png");
    let path = directory.join(&file);
    match std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
    {
        Ok(mut output) => {
            output.write_all(png)?;
            output.sync_all()?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure!(
                std::fs::read(&path)? == png,
                "attachment filename already holds different bytes"
            );
        }
        Err(e) => return Err(e.into()),
    }
    let manifest = directory.join(format!("{digest}.axio-capture.json"));
    let value = serde_json::json!({"schema_version": 1, "media_type": "image/png", "file": file,
        "sha256": digest, "width": width, "height": height});
    let bytes = serde_json::to_vec_pretty(&value)?;
    match std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&manifest)
    {
        Ok(mut output) => {
            output.write_all(&bytes)?;
            output.sync_all()?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure!(
                std::fs::read(&manifest)? == bytes,
                "attachment manifest already differs"
            );
        }
        Err(e) => return Err(e.into()),
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{Context, bail};

    const FIELDS: [&str; 6] = [
        "file",
        "height",
        "media_type",
        "schema_version",
        "sha256",
        "width",
    ];

    /// What a consumer must check before trusting an attachment, as
    /// `docs/attachment-format.md` describes it. It sees only the manifest path.
    fn read(manifest: &Path) -> Result<image::RgbaImage> {
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(manifest)?)?;
        let object = value.as_object().context("manifest is not an object")?;
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        ensure!(keys == FIELDS, "unexpected manifest fields");
        ensure!(value["schema_version"] == 1, "unknown schema version");
        ensure!(value["media_type"] == "image/png", "unknown media type");
        let digest = value["sha256"].as_str().context("sha256")?;
        let file = value["file"].as_str().context("file")?;
        ensure!(
            file == format!("{digest}.png"),
            "file is not named by its hash"
        );
        let name = manifest.file_name().and_then(|n| n.to_str());
        ensure!(
            name == Some(&format!("{digest}.axio-capture.json")),
            "manifest is not named by the image hash"
        );
        let png = std::fs::read(manifest.with_file_name(file))?;
        if format!("{:x}", Sha256::digest(&png)) != digest {
            bail!("image does not match its hash");
        }
        let image =
            image::load_from_memory_with_format(&png, image::ImageFormat::Png)?.into_rgba8();
        ensure!(
            value["width"] == image.width() && value["height"] == image.height(),
            "dimensions differ from the image"
        );
        Ok(image)
    }

    fn scratch() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("axio-handoff-{}", crate::naming::random_suffix()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A 3 x 2 crop with an opaque mask over the first pixel.
    fn redacted() -> (image::RgbaImage, Vec<u8>) {
        let mut image = image::RgbaImage::from_pixel(3, 2, image::Rgba([200, 180, 160, 255]));
        image.put_pixel(0, 0, image::Rgba([18, 20, 19, 255]));
        let png = crate::capture::encode_png_final(&image).unwrap();
        (image, png)
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_independent_reader_recovers_the_exported_pixels_from_the_manifest_alone() {
        let dir = scratch().join("Attachments");
        let (image, png) = redacted();
        let manifest = export(&png, &dir).unwrap();
        assert_eq!(read(&manifest).unwrap(), image);
        let digest = format!("{:x}", Sha256::digest(&png));
        assert_eq!(
            files(&dir),
            [
                format!("{digest}.axio-capture.json"),
                format!("{digest}.png")
            ]
        );
        assert_eq!(
            std::fs::read(dir.join(format!("{digest}.png"))).unwrap(),
            png
        );
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn exporting_the_same_image_again_changes_nothing() {
        let dir = scratch();
        let (_, png) = redacted();
        let first = export(&png, &dir).unwrap();
        let before = std::fs::read(&first).unwrap();
        assert_eq!(export(&png, &dir).unwrap(), first);
        assert_eq!(std::fs::read(&first).unwrap(), before);
        assert_eq!(files(&dir).len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_reader_refuses_a_changed_image_version_or_field() {
        let dir = scratch();
        let (_, png) = redacted();
        let manifest = export(&png, &dir).unwrap();
        let original = std::fs::read_to_string(&manifest).unwrap();

        let newer = original.replace("\"schema_version\": 1", "\"schema_version\": 2");
        assert_ne!(newer, original);
        std::fs::write(&manifest, newer).unwrap();
        assert!(read(&manifest).is_err());

        let extra = original.replacen('{', "{\"source\": \"/home/alex\",", 1);
        std::fs::write(&manifest, extra).unwrap();
        assert!(read(&manifest).is_err());

        std::fs::write(&manifest, &original).unwrap();
        read(&manifest).unwrap();
        let image = manifest.with_file_name(format!("{:x}.png", Sha256::digest(&png)));
        let mut changed = png.clone();
        *changed.last_mut().unwrap() ^= 1;
        std::fs::write(&image, changed).unwrap();
        assert!(read(&manifest).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn export_never_replaces_different_bytes_under_the_same_name() {
        let dir = scratch();
        let (_, png) = redacted();
        let occupied = dir.join(format!("{:x}.png", Sha256::digest(&png)));
        std::fs::write(&occupied, b"other").unwrap();
        assert!(export(&png, &dir).is_err());
        assert_eq!(std::fs::read(&occupied).unwrap(), b"other");
        assert_eq!(files(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn export_writes_nothing_for_input_that_is_not_a_png_image() {
        let dir = scratch().join("Attachments");
        assert!(export(b"not a png", &dir).is_err());
        assert!(export(b"\x89PNG\r\n\x1a\n", &dir).is_err());
        assert!(!dir.exists());
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}

use anyhow::{Context, Result};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::{NamedTempFile, TempPath};
use tiny_skia::Pixmap;

pub fn save(dir: &Path, image: &Pixmap) -> Result<PathBuf> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    write_unique(dir, &format!("Liveshot-{time}"), "png", |out| {
        encode_png(out, image)
    })
    .with_context(|| format!("Не удалось сохранить снимок в {}", dir.display()))
}

#[cfg(any(windows, target_os = "macos", test))]
pub(crate) fn save_gif(
    dir: &Path,
    encode: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<PathBuf> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let stem = format!("Liveshot-{time}");
    write_unique(dir, &stem, "gif", encode).with_context(|| {
        let suggested_path = dir.join(format!("{stem}.gif"));
        format!("Не удалось сохранить GIF в {}", suggested_path.display())
    })
}

pub(crate) fn suggested_name() -> Result<String> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(format!(
        "Liveshot-{}-{:09}.png",
        time.as_secs(),
        time.subsec_nanos()
    ))
}

pub(crate) fn save_selected(path: &Path, replace: bool, image: &Pixmap) -> Result<PathBuf> {
    (|| -> Result<PathBuf> {
        let parent = path.parent().context("Нет папки назначения")?;
        let temp = write_temp(parent, |out| encode_png(out, image))?;
        if replace {
            temp.persist(path)?;
        } else {
            temp.persist_noclobber(path)?;
        }
        Ok(path.to_owned())
    })()
    .with_context(|| format!("Не удалось сохранить снимок в {}", path.display()))
}

fn encode_png(out: &mut dyn Write, image: &Pixmap) -> Result<()> {
    let mut encoder = png::Encoder::new(out, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);

    let mut writer = encoder.write_header()?;
    let mut stream = writer.stream_writer_with_size(64 * 1024)?;

    // GDI produces opaque frames. Write their pixels directly without a second
    // screen-sized buffer. For transparent sources PNG requires straight alpha.
    if image.pixels().iter().all(|pixel| pixel.alpha() == 255) {
        stream.write_all(image.data())?;
    } else {
        let mut row = Vec::with_capacity(image.width() as usize * 4);
        for pixels in image.pixels().chunks_exact(image.width() as usize) {
            row.clear();
            for pixel in pixels {
                let c = pixel.demultiply();
                row.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
            }
            stream.write_all(&row)?;
        }
    }

    stream.finish()?;
    writer.finish()?;
    Ok(())
}

fn write_unique(
    dir: &Path,
    stem: &str,
    extension: &str,
    encode: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<PathBuf> {
    publish_unique(
        write_temp(dir, encode)?.into_temp_path(),
        dir,
        stem,
        extension,
    )
}

fn publish_unique(mut temp: TempPath, dir: &Path, stem: &str, extension: &str) -> Result<PathBuf> {
    for number in 0u64.. {
        let name = if number == 0 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem}-{number}.{extension}")
        };
        let path = dir.join(name);

        match temp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => temp = error.path,
            Err(error) => return Err(error.error.into()),
        }
    }
    unreachable!()
}

#[cfg(any(windows, target_os = "macos", test))]
pub(crate) fn save_video<T>(
    dir: &Path,
    encode: impl FnOnce(&Path) -> Result<T>,
) -> Result<(PathBuf, T)> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let stem = format!("Liveshot-{time}");
    (|| -> Result<_> {
        // Both system encoders open their own URL. Reserve a private directory on
        // the destination volume so that nobody else can claim the temporary name.
        let scratch = tempfile::tempdir_in(dir)?;
        let path = scratch.path().join("recording.partial");
        let result = encode(&path)?;
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)?
            .sync_all()?;
        let path = publish_unique(TempPath::try_from_path(path)?, dir, &stem, "mp4")?;
        Ok((path, result))
    })()
    .with_context(|| {
        format!(
            "Не удалось сохранить запись в {}",
            dir.join(format!("{stem}.mp4")).display()
        )
    })
}

fn write_temp(
    dir: &Path,
    encode: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<NamedTempFile> {
    let mut temp = NamedTempFile::new_in(dir)?;
    let mut writer = BufWriter::new(temp.as_file_mut());
    encode(&mut writer)?;
    writer.flush()?;
    drop(writer);
    Ok(temp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_pixels_survive_png_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let mut image = Pixmap::new(8, 3).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(140, 70, 32, 127));

        let file = save(dir.path(), &image).unwrap();
        assert_eq!(Pixmap::load_png(file).unwrap(), image);
    }

    #[test]
    fn png_roundtrip_and_existing_name_survives() {
        let dir = tempfile::tempdir().unwrap();
        let mut image = Pixmap::new(3, 2).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(32, 64, 96, 255));
        let path = save(dir.path(), &image).unwrap();
        assert_eq!(Pixmap::load_png(&path).unwrap(), image);

        let stem = path.file_stem().unwrap().to_str().unwrap();
        let mut second_image = image.clone();
        second_image.fill(tiny_skia::Color::WHITE);

        let other = write_unique(dir.path(), stem, "png", |w| {
            Ok(w.write_all(&second_image.encode_png()?)?)
        })
        .unwrap();
        assert_eq!(Pixmap::load_png(&other).unwrap(), second_image);
        assert_ne!(other, path);
        assert_eq!(Pixmap::load_png(path).unwrap(), image);
    }

    #[test]
    fn gif_uses_next_free_name_without_replacing_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("Liveshot-123.gif");
        std::fs::write(&existing, b"original recording").unwrap();

        let saved = write_unique(dir.path(), "Liveshot-123", "gif", |out| {
            out.write_all(b"new recording")?;
            Ok(())
        })
        .unwrap();

        assert_eq!(saved, dir.path().join("Liveshot-123-1.gif"));
        assert_eq!(std::fs::read(saved).unwrap(), b"new recording");
        assert_eq!(std::fs::read(existing).unwrap(), b"original recording");
    }

    #[test]
    fn selected_path_is_written_and_existing_file_requires_permission_to_replace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("selected name.png");
        let mut image = Pixmap::new(8, 3).unwrap();
        image.fill(tiny_skia::Color::WHITE);
        assert_eq!(save_selected(&path, false, &image).unwrap(), path);
        let original = Pixmap::load_png(&path).unwrap();

        image.fill(tiny_skia::Color::BLACK);
        assert!(save_selected(&path, false, &image).is_err());
        assert_eq!(Pixmap::load_png(&path).unwrap(), original);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert_eq!(save_selected(&path, true, &image).unwrap(), path);
        assert_eq!(Pixmap::load_png(&path).unwrap(), image);
    }

    #[test]
    fn video_is_only_published_after_the_encoder_finishes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let original = path.join("Liveshot-1.mp4");
        std::fs::write(&original, b"old").unwrap();
        for error in ["write: disk full", "finalize: disk full"] {
            let result: Result<(PathBuf, ())> = save_video(path, |temp| {
                std::fs::write(temp, b"incomplete")?;
                anyhow::bail!(error)
            });
            assert!(format!("{:#}", result.unwrap_err()).contains(path.to_str().unwrap()));
            assert_eq!(std::fs::read_dir(path).unwrap().count(), 1);
        }
        assert!(save_video(&original, |_| Ok(())).is_err());
        let temp = write_temp(path, |out| Ok(out.write_all(b"finished")?)).unwrap();
        let saved = publish_unique(temp.into_temp_path(), path, "Liveshot-1", "mp4").unwrap();
        assert_eq!(saved, path.join("Liveshot-1-1.mp4"));
        assert_eq!(std::fs::read(original).unwrap(), b"old");
        assert_eq!(std::fs::read(saved).unwrap(), b"finished");
    }

    #[test]
    fn partial_write_never_published() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("old.png"), b"previous").unwrap();

        let failure = write_unique(dir.path(), "old", "png", |w| {
            w.write_all(b"partial")?;
            anyhow::bail!("disk full")
        });

        assert!(failure.is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert_eq!(
            std::fs::read(dir.path().join("old.png")).unwrap(),
            b"previous"
        );
    }
}

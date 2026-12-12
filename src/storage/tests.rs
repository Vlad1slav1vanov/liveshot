use super::publish::{publish_unique, write_temp, write_unique};
use super::*;
use anyhow::Result;
use std::path::PathBuf;
use tiny_skia::Pixmap;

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

#[test]
fn concurrent_publishers_keep_both_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let ready = std::sync::Barrier::new(2);
    let save = |byte: u8| {
        write_unique(dir.path(), "same", "png", |out| {
            out.write_all(&[byte])?;
            ready.wait();
            Ok(())
        })
        .unwrap()
    };
    std::thread::scope(|scope| {
        let other = scope.spawn(|| save(1));
        let path = save(2);
        let first = other.join().unwrap();
        assert_ne!(first, path);
        assert_eq!(std::fs::read(first).unwrap(), [1]);
        assert_eq!(std::fs::read(path).unwrap(), [2]);
    });
}

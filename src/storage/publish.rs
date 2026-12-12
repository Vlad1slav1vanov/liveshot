#[cfg(any(windows, target_os = "macos", test))]
use anyhow::Context;
use anyhow::Result;
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};
#[cfg(any(windows, target_os = "macos", test))]
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::{NamedTempFile, TempPath};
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

pub(super) fn write_unique(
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

pub(super) fn publish_unique(
    mut temp: TempPath,
    dir: &Path,
    stem: &str,
    extension: &str,
) -> Result<PathBuf> {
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

pub(super) fn write_temp(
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

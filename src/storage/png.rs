use super::publish::{write_temp, write_unique};
use anyhow::{Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tiny_skia::Pixmap;

pub fn save(dir: &Path, image: &Pixmap) -> Result<PathBuf> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    write_unique(dir, &format!("Liveshot-{time}"), "png", |out| {
        encode_png(out, image)
    })
    .with_context(|| format!("Не удалось сохранить снимок в {}", dir.display()))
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

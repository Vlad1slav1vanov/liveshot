use super::{Event, EventLoopProxy, Kind, Thumbnails};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tiny_skia::Pixmap;

const LIMIT: usize = 20;
const MAX_WIDTH: u32 = 160;
const MAX_HEIGHT: u32 = 90;
pub(super) fn spawn(
    proxy: EventLoopProxy<Event>,
    id: u64,
    path: PathBuf,
    kind: Kind,
    cancel: Arc<AtomicBool>,
    still: bool,
) {
    let _ = std::thread::Builder::new()
        .name("liveshot-preview".into())
        .spawn(move || {
            if let Ok(images) = decode(&path, kind, still, &cancel)
                && !cancel.load(Ordering::Relaxed)
            {
                let _ = proxy.send_event(Event::Thumbnail(id, images));
            }
        });
}

fn thumbnail(w: u32, h: u32) -> Result<Pixmap> {
    let scale = (MAX_WIDTH as f64 / w as f64)
        .min(MAX_HEIGHT as f64 / h as f64)
        .min(1.);
    Pixmap::new(
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    )
    .context("Нет миниатюры")
}

fn decode(path: &Path, kind: Kind, still: bool, cancel: &AtomicBool) -> Result<Thumbnails> {
    ensure!(!cancel.load(Ordering::Relaxed), "Отменено");
    if kind == Kind::Png {
        let image = Pixmap::load_png(path)?;
        let (w, h) = (image.width(), image.height());
        let mut preview = thumbnail(w, h)?;
        let scale = tiny_skia::Transform::from_scale(
            preview.width() as f32 / w as f32,
            preview.height() as f32 / h as f32,
        );
        preview.draw_pixmap(
            0,
            0,
            image.as_ref(),
            &tiny_skia::PixmapPaint {
                quality: tiny_skia::FilterQuality::Bilinear,
                ..Default::default()
            },
            scale,
            None,
        );
        return Ok(Thumbnails {
            size: Some((w, h)),
            frames: vec![(preview, Duration::ZERO)],
            duration: None,
        });
    }
    // Count encoded delays without decoding every frame of a long recording.
    let mut metadata = gif::DecodeOptions::new();
    metadata.skip_frame_decoding(true);
    let mut reader = metadata.read_info(BufReader::new(File::open(path)?))?;
    let (w, h) = (u32::from(reader.width()), u32::from(reader.height()));
    let mut duration = Duration::ZERO;
    while let Some(frame) = reader.read_next_frame()? {
        ensure!(!cancel.load(Ordering::Relaxed), "Отменено");
        duration += Duration::from_millis(u64::from(frame.delay) * 10);
    }
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(BufReader::new(File::open(path)?))?;
    let mut canvas = thumbnail(w, h)?;
    let mut frames = vec![];
    while frames.len() < if still { 1 } else { LIMIT } && !cancel.load(Ordering::Relaxed) {
        let Some(frame) = decoder.read_next_frame()? else {
            break;
        };
        // Liveshot writes changed subrectangles. Composite directly onto the
        // small canvas so only the decoder ever retains a full source frame.
        let (left, top) = (u32::from(frame.left), u32::from(frame.top));
        let (fw, fh) = (u32::from(frame.width), u32::from(frame.height));
        let (tw, th) = (canvas.width(), canvas.height());
        for y in 0..th {
            let sy = (y * h / th).wrapping_sub(top);
            if sy >= fh {
                continue;
            }
            for x in 0..tw {
                let sx = (x * w / tw).wrapping_sub(left);
                if sx >= fw {
                    continue;
                }
                let src = ((sy * fw + sx) * 4) as usize;
                if frame.buffer[src + 3] != 0 {
                    let dst = ((y * tw + x) * 4) as usize;
                    canvas.data_mut()[dst..dst + 4].copy_from_slice(&frame.buffer[src..src + 4]);
                }
            }
        }
        frames.push((
            canvas.clone(),
            Duration::from_millis((u64::from(frame.delay) * 10).max(40)),
        ));
    }
    Ok(Thumbnails {
        size: Some((w, h)),
        duration: Some(duration),
        frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_preview_limits_animation_without_shortening_duration() {
        let file = tempfile::NamedTempFile::new().unwrap();
        {
            let mut writer =
                gif::Encoder::new(file.reopen().unwrap(), 320, 180, &[255, 0, 0, 0, 255, 0])
                    .unwrap();
            for index in 0..24 {
                let frame = gif::Frame {
                    width: 320,
                    height: 180,
                    delay: 5,
                    buffer: vec![index % 2; 320 * 180].into(),
                    ..Default::default()
                };
                writer.write_frame(&frame).unwrap();
            }
        }
        for still in [true, false] {
            let images = decode(file.path(), Kind::Gif, still, &AtomicBool::new(false)).unwrap();
            assert_eq!(images.duration, Some(Duration::from_millis(1200)));
            assert_eq!(images.size, Some((320, 180)));
            assert_eq!(images.frames.len(), if still { 1 } else { 20 });
            assert_eq!(images.frames[0].0.data().len(), 160 * 90 * 4);
        }
        assert!(decode(file.path(), Kind::Gif, false, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn corrupt_or_deleted_png_never_yields_an_unrelated_preview() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_owned();
        assert!(decode(&path, Kind::Png, false, &AtomicBool::default()).is_err());
        let mut image = Pixmap::new(500, 200).unwrap();
        image.fill(tiny_skia::Color::WHITE);
        image.save_png(&path).unwrap();
        let preview = decode(&path, Kind::Png, false, &AtomicBool::default()).unwrap();
        assert_eq!(preview.size, Some((500, 200)));
        assert_eq!(preview.frames[0].0.height(), 64);
        drop(file);
        assert!(decode(&path, Kind::Png, false, &AtomicBool::default()).is_err());
    }
}

mod audio;
#[cfg(test)]
mod audio_probe;
#[cfg(any(windows, test))]
mod cursor;
mod frame;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;

#[cfg(windows)]
use windows as platform;

mod target;
mod timeline;

use super::{
    Format, Saved,
    effects::{Effects, Sample},
    paint::{Channels, Overlay},
};
use crate::{
    settings::{AudioMix, AudioSources},
    storage,
};
use anyhow::{Context, Result};
use audio::{Mixer, SECOND};
use frame::Frame;
use std::{
    fmt,
    path::Path,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};
pub(crate) use target::Target;
use timeline::{audio_until, check_cancelled, next_frame_index, wait_for_picture};

#[derive(Debug)]
pub(crate) struct Cancelled;
impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Подготовка записи отменена")
    }
}
impl std::error::Error for Cancelled {}

pub(crate) struct Options {
    pub audio: AudioSources,
    pub audio_mix: AudioMix,
    pub show_cursor: bool,
    pub effects: Effects,
    pub preview: bool,
}

struct Encoded {
    size: (u32, u32),
    duration: Duration,
    interrupted: Option<String>,
    preview: Option<tiny_skia::Pixmap>,
}

impl Encoded {
    fn published(self, path: std::path::PathBuf) -> Saved {
        Saved {
            path,
            format: Format::Mp4,
            size: self.size,
            duration: self.duration,
            interrupted: self.interrupted,
            preview: self.preview,
        }
    }
}

pub(crate) fn save(
    target: Target,
    options: Options,
    dir: &Path,
    stop: &Receiver<Instant>,
    started: impl FnOnce(Instant),
) -> Result<Saved> {
    let (path, encoded) = storage::save_video(dir, |path| {
        check_cancelled(stop)?;
        #[cfg(windows)]
        let _com = platform::Apartment::new()?;
        let source = platform::Source::new(target, options.audio, options.show_cursor)?;
        encode(source, options, path, stop, started)
    })?;
    Ok(encoded.published(path))
}

trait Pictures {
    fn frame(&mut self) -> &mut Frame;
    fn poll(&mut self, mixer: &mut Mixer) -> Result<bool>;
    fn poll_audio(&mut self, _mixer: &mut Mixer) -> Result<()> {
        Ok(())
    }
}

impl Pictures for platform::Source {
    fn frame(&mut self) -> &mut Frame {
        &mut self.frame
    }
    fn poll(&mut self, mixer: &mut Mixer) -> Result<bool> {
        self.poll(mixer)
    }
    fn poll_audio(&mut self, mixer: &mut Mixer) -> Result<()> {
        self.poll_audio(mixer)
    }
}

/// Keep the picture for its whole presentation interval. Polling the next
/// source image or receiving a menu command cannot change it retroactively.
struct Pending {
    frame: Frame,
    overlay: Overlay,
}

impl Pending {
    fn new(first: &mut Frame, sample: &Sample, at: Instant) -> Self {
        let frame = Frame {
            rect: first.rect,
            size: first.size,
            pixels: vec![0; first.pixels.len()],
        };
        let overlay = Overlay::new(
            (frame.rect.width(), frame.rect.height()),
            frame.size.width(),
            Channels::Bgra,
        );
        let mut pending = Self { frame, overlay };
        pending.prepare(Some(first), sample, at);
        pending
    }

    fn prepare(&mut self, fresh: Option<&mut Frame>, sample: &Sample, at: Instant) {
        let restored = fresh.is_none() && self.overlay.visible();
        if let Some(next) = fresh {
            std::mem::swap(&mut self.frame.pixels, &mut next.pixels);
        } else if self.overlay.changes(sample) {
            self.overlay.restore(&mut self.frame.pixels);
        } else {
            return;
        }
        self.overlay.draw(&mut self.frame.pixels, sample, at);
        // The extra column and row must mirror the final composited edges,
        // including the first clean frame after a click or a switch-off.
        if restored || self.overlay.visible() {
            self.frame.pad_edges();
        }
    }
}

fn encode(
    mut source: impl Pictures,
    options: Options,
    path: &Path,
    stop: &Receiver<Instant>,
    started: impl FnOnce(Instant),
) -> Result<Encoded> {
    check_cancelled(stop)?;
    let audio = options.audio;
    let has_audio = audio.microphone || audio.system;
    let mut writer = platform::Writer::new(path, source.frame().size, has_audio)?;
    let mut mixer = Mixer::with_mix(audio, options.audio_mix);
    let deadline = Instant::now() + Duration::from_secs(8);
    let wall = wait_for_picture(stop, deadline, || source.poll(&mut mixer))?;
    let origin = platform::clock();
    let mut pending = Pending::new(source.frame(), &options.effects.sample(wall), wall);
    started(wall);
    let size = pending.frame.size;
    let thumbnail = options
        .preview
        .then(|| preview_frame(&pending.frame))
        .flatten();
    let mut pts = 0;
    let mut index = 0;
    let mut interrupted = None;
    let end = loop {
        let next = (index + 1) * SECOND / 30;
        let due = wall + Duration::from_nanos(next as u64 * 100);
        let stopped = match stop.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(at) => Some(at),
            Err(RecvTimeoutError::Disconnected) => Some(Instant::now()),
            Err(RecvTimeoutError::Timeout) => None,
        };
        let update = if stopped.is_some() {
            source.poll_audio(&mut mixer).map(|()| false)
        } else {
            source.poll(&mut mixer)
        };
        let stopped = stopped.or_else(|| stop.try_recv().ok());
        let now = stopped.unwrap_or_else(Instant::now);
        let elapsed = (now.saturating_duration_since(wall).as_nanos() / 100) as i64;
        index = next_frame_index(index, elapsed);
        let end = if stopped.is_some() {
            elapsed
        } else {
            index * SECOND / 30
        }
        .max(pts + 1);
        // Snapshot the incoming picture's effects before potential writer
        // backpressure. A Stop closes the current interval without a new one.
        let next_sample =
            (stopped.is_none() && update.is_ok()).then(|| options.effects.sample(now));
        writer.video(&pending.frame.pixels, pts, end - pts)?;
        pts = end;
        match (update, next_sample) {
            (Err(error), _) => {
                interrupted = Some(format!("{error:#}"));
                break end;
            }
            (Ok(fresh), Some(sample)) => {
                pending.prepare(fresh.then(|| source.frame()), &sample, now);
            }
            (_, None) => break end,
        }
        if has_audio {
            // The desktop read and encoder may have blocked since the last
            // drain, while the independent audio capture kept receiving.
            if let Err(error) = source.poll_audio(&mut mixer) {
                interrupted = Some(format!("{error:#}"));
                break end;
            }
            // Endpoint packets arrive in batches after their presentation time.
            audio_until(
                &mut writer,
                &mut mixer,
                origin,
                end.saturating_sub(SECOND / 10),
            )?;
        }
    };
    if has_audio {
        let deadline = Instant::now()
            + if interrupted.is_some() {
                Duration::ZERO
            } else {
                Duration::from_millis(100)
            };
        if let Err(error) = timeline::collect_tail(&mut source, &mut mixer, origin + end, deadline)
        {
            interrupted.get_or_insert_with(|| format!("{error:#}"));
        }
    }
    drop(source);
    let finalize = (|| -> Result<()> {
        if has_audio {
            audio_until(&mut writer, &mut mixer, origin, end)?;
        }
        writer.finish(end)
    })();
    if let Some(reason) = &interrupted {
        finalize.with_context(|| format!("{reason}. Не удалось завершить фрагмент"))?;
    } else {
        finalize?;
    }
    Ok(Encoded {
        size: (size.width(), size.height()),
        duration: Duration::from_nanos(end as u64 * 100),
        interrupted,
        preview: thumbnail,
    })
}

// Keep only a reduced copy of the first frame while the encoder owns the video.
fn preview_frame(frame: &frame::Frame) -> Option<tiny_skia::Pixmap> {
    let (w, h) = (frame.size.width(), frame.size.height());
    let scale = (160. / w as f64).min(90. / h as f64).min(1.);
    let width = ((w as f64 * scale).round() as u32).max(1);
    let height = ((h as f64 * scale).round() as u32).max(1);
    let mut image = tiny_skia::Pixmap::new(width, height)?;
    for (row, pixels) in image
        .data_mut()
        .chunks_exact_mut(4 * width as usize)
        .enumerate()
    {
        let y = row * h as usize / height as usize;
        for (col, out) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = col * w as usize / width as usize;
            let p = (y * w as usize + x) * 4;
            out.copy_from_slice(&[
                frame.pixels[p + 2],
                frame.pixels[p + 1],
                frame.pixels[p],
                255,
            ]);
        }
    }
    Some(image)
}

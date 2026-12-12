mod encoder;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub(crate) use macos::Region;
#[cfg(windows)]
pub(crate) use windows::Region;

use super::effects::Effects;
use anyhow::Result;
use std::{
    io::Write,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn save(
    region: Region,
    show_cursor: bool,
    effects: Effects,
    dir: &std::path::Path,
    stop: &Receiver<Instant>,
    started: impl FnOnce(Instant),
) -> Result<super::Saved> {
    let size = region.size();
    let mut duration = Duration::ZERO;
    let path = crate::storage::save_gif(dir, |output| {
        #[cfg(windows)]
        let read = windows::open(region, show_cursor)?;
        #[cfg(target_os = "macos")]
        let read = region.open(show_cursor)?;
        duration = write_frames(output, size, stop, &effects, read, started)?;
        Ok(())
    })?;
    Ok(super::Saved {
        format: super::Format::Gif,
        path,
        size,
        duration,
        interrupted: None,
        preview: None,
    })
}

fn first_frame(deadline: Instant, mut read: impl FnMut() -> Result<bool>) -> Result<Instant> {
    // GIF must publish one live frame even if Stop arrives during startup.
    loop {
        if read()? {
            return Ok(Instant::now());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        anyhow::ensure!(
            !remaining.is_zero(),
            "Не удалось получить первый живой кадр GIF"
        );
        std::thread::sleep(FIRST_FRAME_POLL_INTERVAL.min(remaining));
    }
}

const FRAME_INTERVAL: Duration = Duration::from_millis(100);
const FIRST_FRAME_POLL_INTERVAL: Duration = Duration::from_millis(15);
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(5);

fn write_frames(
    output: &mut dyn Write,
    (width, height): (u32, u32),
    stop: &Receiver<Instant>,
    effects: &Effects,
    mut read_frame: impl FnMut(&mut Vec<u8>) -> Result<bool>,
    started: impl FnOnce(Instant),
) -> Result<Duration> {
    let mut gif = encoder::GifEncoder::new(output, width, height)?;
    let mut pixels = Vec::new();
    let first = first_frame(Instant::now() + FIRST_FRAME_TIMEOUT, || {
        read_frame(&mut pixels)
    })?;
    gif.push_capture(&mut pixels, true, &effects.sample(first), first, first)?;
    started(first);

    let mut captured_at = first;
    let stopped_at = loop {
        let next = captured_at + FRAME_INTERVAL;
        match stop.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(stopped_at) => break stopped_at,
            Err(RecvTimeoutError::Disconnected) => break Instant::now(),
            Err(RecvTimeoutError::Timeout) => {
                captured_at = Instant::now();
                let frame = read_frame(&mut pixels);
                // A stop can race the timeout, before this sample starts.
                let stopping = stop.try_recv().ok();
                if let Some(stopped_at) = stopping
                    && stopped_at <= captured_at
                {
                    break stopped_at;
                }
                gif.push_capture(
                    &mut pixels,
                    frame?,
                    &effects.sample(captured_at),
                    captured_at,
                    first,
                )?;
                if let Some(stopped_at) = stopping {
                    break stopped_at;
                }
            }
        }
    };

    gif.finish(stopped_at.saturating_duration_since(first))
}

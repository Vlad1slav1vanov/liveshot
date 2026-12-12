mod region;
#[cfg(test)]
mod tests;
use crate::recording::{
    effects::Sample,
    paint::{Channels, Overlay},
};
use anyhow::{Context, Result, ensure};
use gif::{Encoder, Frame, Repeat};
use region::Region;
use std::io::Write;
use std::time::{Duration, Instant};

pub(super) struct GifEncoder<W: Write> {
    encoder: Encoder<W>,
    width: u16,
    height: u16,
    frame_bytes: usize,
    pending: Vec<u8>,
    first_capture: Option<Duration>,
    pending_since_cs: u128,
    written: Duration,
    region: Option<Region>,
    overlay: Overlay,
}

impl<W: Write> GifEncoder<W> {
    pub(super) fn new(out: W, width: u32, height: u32) -> Result<Self> {
        let width = u16::try_from(width).context("Слишком широкая область для GIF")?;
        let height = u16::try_from(height).context("Слишком высокая область для GIF")?;
        ensure!(width > 0 && height > 0, "Пустая область записи GIF");
        let frame_bytes = usize::from(width)
            .checked_mul(usize::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .context("Слишком большая область записи GIF")?;
        let mut encoder =
            Encoder::new(out, width, height, &[]).context("Не удалось записать заголовок GIF")?;
        encoder
            .set_repeat(Repeat::Infinite)
            .context("Не удалось записать параметры повтора GIF")?;
        Ok(Self {
            encoder,
            width,
            height,
            frame_bytes,
            pending: Vec::new(),
            first_capture: None,
            pending_since_cs: 0,
            written: Duration::ZERO,
            region: None,
            overlay: Overlay::new((width.into(), height.into()), width.into(), Channels::Rgba),
        })
    }

    pub(super) fn push_capture(
        &mut self,
        rgba: &mut Vec<u8>,
        fresh: bool,
        sample: &Sample,
        at: Instant,
        first: Instant,
    ) -> Result<()> {
        if !fresh {
            if !self.overlay.changes(sample) {
                return Ok(());
            }
            // The encoder owns the most recent full RGBA picture until the
            // next change. Restore only its covered spans in a scratch buffer.
            rgba.clone_from(&self.pending);
            self.overlay.restore(rgba);
        }
        ensure!(rgba.len() == self.frame_bytes, "Неверный размер кадра GIF");
        self.overlay.draw(rgba, sample, at);
        self.push_frame(rgba, at.duration_since(first))
    }

    /// Keeps the latest changed frame and returns the previous buffer for reuse.
    pub(super) fn push_frame(&mut self, rgba: &mut Vec<u8>, captured_at: Duration) -> Result<()> {
        ensure!(rgba.len() == self.frame_bytes, "Неверный размер кадра GIF");
        let started_at = *self.first_capture.get_or_insert(captured_at);
        if self.pending == *rgba {
            return Ok(());
        }

        let elapsed = captured_at
            .checked_sub(started_at)
            .context("Нарушен порядок кадров GIF")?;
        let next_frame_cs = rounded_centiseconds(elapsed);
        let delay = next_frame_cs
            .checked_sub(self.pending_since_cs)
            .context("Нарушен порядок кадров GIF")?;
        // A discarded zero-delay frame cannot become the next reference.
        self.region = if self.write_pending(delay)? {
            Region::changed(&self.pending, rgba, self.width)
        } else {
            None
        };
        self.pending_since_cs = next_frame_cs;
        std::mem::swap(&mut self.pending, rgba);
        Ok(())
    }

    pub(super) fn finish(mut self, stopped_at: Duration) -> Result<Duration> {
        let started_at = self.first_capture.context("Запись GIF не получила кадры")?;
        let end_cs = rounded_centiseconds(stopped_at.saturating_sub(started_at));
        // A stop can round to the same centisecond as the final frame.
        let delay = end_cs.saturating_sub(self.pending_since_cs).max(1);
        self.write_pending(delay)?;
        self.encoder
            .into_inner()
            .context("Не удалось завершить запись GIF")?;
        Ok(self.written)
    }

    fn write_pending(&mut self, mut delay: u128) -> Result<bool> {
        if delay == 0 {
            return Ok(false);
        }

        // Favor fast palette training for live 10 fps capture.
        let mut frame = self
            .region
            .as_ref()
            .and_then(|region| region.frame(&self.pending, self.width))
            .unwrap_or_else(|| {
                Frame::from_rgba_speed(self.width, self.height, &mut self.pending, 30)
            });
        frame.dispose = gif::DisposalMethod::Keep;
        // A single GIF delay can hold at most 655.35 seconds.
        while delay > 0 {
            frame.delay = delay.min(u128::from(u16::MAX)) as u16;
            self.encoder
                .write_frame(&frame)
                .context("Не удалось записать кадр GIF")?;
            self.written += Duration::from_millis(u64::from(frame.delay) * 10);
            delay -= u128::from(frame.delay);
        }
        Ok(region::lossless(&frame))
    }
}

fn rounded_centiseconds(elapsed: Duration) -> u128 {
    // Rounding elapsed time before taking differences avoids accumulated drift.
    (elapsed.as_millis() + 5) / 10
}

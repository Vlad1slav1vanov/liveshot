use anyhow::{Context, Result, ensure};
use gif::{Encoder, Frame, Repeat};
use std::io::Write;
use std::time::Duration;

pub(super) struct GifEncoder<W: Write> {
    encoder: Encoder<W>,
    width: u16,
    height: u16,
    frame_bytes: usize,
    pending: Vec<u8>,
    first_capture: Option<Duration>,
    pending_since_cs: u128,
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
        })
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
        self.write_pending(delay)?;
        self.pending_since_cs = next_frame_cs;
        std::mem::swap(&mut self.pending, rgba);
        Ok(())
    }

    pub(super) fn finish(mut self, stopped_at: Duration) -> Result<()> {
        let started_at = self.first_capture.context("Запись GIF не получила кадры")?;
        let end_cs = rounded_centiseconds(stopped_at.saturating_sub(started_at));
        // An immediate stop can arrive before the first capture completes.
        let delay = end_cs.max(1).saturating_sub(self.pending_since_cs);
        self.write_pending(delay)?;
        self.encoder
            .into_inner()
            .context("Не удалось завершить запись GIF")?;
        Ok(())
    }

    fn write_pending(&mut self, mut delay: u128) -> Result<()> {
        if delay == 0 {
            return Ok(());
        }

        // Favor fast palette training for live 10 fps capture.
        let mut frame = Frame::from_rgba_speed(self.width, self.height, &mut self.pending, 30);
        // A single GIF delay can hold at most 655.35 seconds.
        while delay > 0 {
            frame.delay = delay.min(u128::from(u16::MAX)) as u16;
            self.encoder
                .write_frame(&frame)
                .context("Не удалось записать кадр GIF")?;
            delay -= u128::from(frame.delay);
        }
        Ok(())
    }
}

fn rounded_centiseconds(elapsed: Duration) -> u128 {
    // Rounding elapsed time before taking differences avoids accumulated drift.
    (elapsed.as_millis() + 5) / 10
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io};

    #[test]
    fn playback_preserves_movement_pause_missed_frame_and_stop_time() {
        const WIDTH: u32 = 4;
        const HEIGHT: u32 = 2;
        let dir = tempfile::tempdir().unwrap();
        let path = crate::storage::save_gif(dir.path(), |out| {
            let mut gif = GifEncoder::new(out, WIDTH, HEIGHT)?;
            let mut rgba = Vec::new();
            for (millis, cursor_x) in [(13, 0), (161, 1), (600, 1), (1800, 1), (2167, 2), (2466, 3)]
            {
                rgba.clear();
                for pixel in 0..WIDTH * HEIGHT {
                    let red = if pixel == cursor_x { 255 } else { 0 };
                    rgba.extend_from_slice(&[red, 0, 0, 255]);
                }
                gif.push_frame(&mut rgba, Duration::from_millis(millis))?;
            }
            gif.finish(Duration::from_millis(2548))
        })
        .unwrap();

        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(fs::File::open(path).unwrap()).unwrap();
        assert_eq!(
            (decoder.width(), decoder.height()),
            (WIDTH as u16, HEIGHT as u16)
        );

        let mut total_cs = 0;
        for (cursor_x, expected_delay) in [15, 200, 30, 9].into_iter().enumerate() {
            let frame = decoder.read_next_frame().unwrap().unwrap();
            assert_eq!(frame.delay, expected_delay);
            assert_eq!((frame.width, frame.height), (WIDTH as u16, HEIGHT as u16));
            for (index, pixel) in frame.buffer.as_chunks::<4>().0.iter().enumerate() {
                let expected_red = if index == cursor_x { 255 } else { 0 };
                assert_eq!(*pixel, [expected_red, 0, 0, 255]);
            }
            total_cs += frame.delay;
        }
        assert!(decoder.read_next_frame().unwrap().is_none());
        assert_eq!(decoder.repeat(), Repeat::Infinite);
        assert!((u64::from(total_cs) * 10).abs_diff(2548 - 13) <= 5);
    }

    #[test]
    fn immediate_stop_writes_one_live_frame() {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes, 1, 1).unwrap();
        encoder
            .push_frame(&mut vec![0, 0, 0, 255], Duration::from_millis(8))
            .unwrap();
        encoder.finish(Duration::from_millis(2)).unwrap();

        let mut decoder = gif::Decoder::new(bytes.as_slice()).unwrap();
        assert_eq!(decoder.read_next_frame().unwrap().unwrap().delay, 1);
        assert!(decoder.read_next_frame().unwrap().is_none());
    }

    #[test]
    fn pause_beyond_gif_delay_limit_is_split_without_losing_time() {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes, 1, 1).unwrap();
        encoder
            .push_frame(&mut vec![0, 0, 0, 255], Duration::ZERO)
            .unwrap();
        encoder.finish(Duration::from_millis(655_550)).unwrap();

        let mut decoder = gif::Decoder::new(bytes.as_slice()).unwrap();
        assert_eq!(decoder.read_next_frame().unwrap().unwrap().delay, u16::MAX);
        assert_eq!(decoder.read_next_frame().unwrap().unwrap().delay, 20);
        assert!(decoder.read_next_frame().unwrap().is_none());
    }

    #[test]
    fn disk_failure_writing_trailer_prevents_publication() {
        struct DiskFullAtTrailer<'a>(&'a mut dyn Write);

        impl Write for DiskFullAtTrailer<'_> {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                if data == [0x3b] {
                    self.0.flush()?;
                    return Err(io::Error::new(io::ErrorKind::StorageFull, "disk full"));
                }
                self.0.write(data)
            }

            fn flush(&mut self) -> io::Result<()> {
                self.0.flush()
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("previous.gif");
        fs::write(&existing, b"previous recording").unwrap();

        let error = crate::storage::save_gif(dir.path(), |out| {
            let mut encoder = GifEncoder::new(DiskFullAtTrailer(out), 1, 1)?;
            encoder.push_frame(&mut vec![0, 0, 0, 255], Duration::ZERO)?;
            encoder.finish(Duration::from_millis(100))
        })
        .unwrap_err();

        let message = format!("{error:#}");
        assert!(message.contains(dir.path().to_str().unwrap()));
        assert!(message.contains("Не удалось завершить запись GIF"));
        assert!(message.contains("disk full"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert_eq!(fs::read(existing).unwrap(), b"previous recording");
    }
}

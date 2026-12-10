mod gif;

use anyhow::Result;
use std::{
    io::Write,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::Region as MacRegion;
#[cfg(any(windows, target_os = "macos"))]
mod session;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use session::Session;

const FRAME_INTERVAL: Duration = Duration::from_millis(100);
const FIRST_FRAME_POLL_INTERVAL: Duration = Duration::from_millis(15);
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) use crate::recording_stage::Stage;

fn write_frames(
    output: &mut dyn Write,
    (width, height): (u32, u32),
    stop: &Receiver<Instant>,
    mut read_frame: impl FnMut(&mut Vec<u8>) -> Result<bool>,
    started: impl FnOnce(Instant),
) -> Result<()> {
    let mut gif = gif::GifEncoder::new(output, width, height)?;
    let mut pixels = Vec::new();
    let deadline = Instant::now() + FIRST_FRAME_TIMEOUT;
    let first = loop {
        let sampled_at = Instant::now();
        if read_frame(&mut pixels)? {
            break sampled_at;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        anyhow::ensure!(
            !remaining.is_zero(),
            "Не удалось получить первый живой кадр GIF"
        );
        std::thread::sleep(FIRST_FRAME_POLL_INTERVAL.min(remaining));
    };
    gif.push_frame(&mut pixels, Duration::ZERO)?;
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
                if frame? {
                    gif.push_frame(&mut pixels, captured_at.duration_since(first))?;
                }
                if let Some(stopped_at) = stopping {
                    break stopped_at;
                }
            }
        }
    };

    gif.finish(stopped_at.saturating_duration_since(first))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs, sync::mpsc};

    #[test]
    fn stopping_while_starting_is_idempotent_and_quit_waits_for_the_same_finish() {
        let mut stage = Stage::default();
        assert!(stage.stop(false));
        stage.started();
        assert!(!stage.stop(false));
        assert!(!stage.exit_requested());
        assert!(!stage.stop(true));
        assert!(stage.exit_requested());
    }

    #[test]
    fn quitting_during_capture_requests_one_stop_and_preserves_exit() {
        let mut stage = Stage::default();
        stage.started();
        assert_eq!(stage, Stage::Capturing);
        assert!(stage.stop(true));
        assert!(!stage.stop(false));
        assert!(stage.exit_requested());
    }

    #[test]
    fn stop_during_start_publishes_one_single_frame_gif() {
        let dir = tempfile::tempdir().unwrap();
        let (stop, commands) = mpsc::channel();
        stop.send(Instant::now()).unwrap();

        let mut frames = 0;
        let path = crate::storage::save_gif(dir.path(), |output| {
            write_frames(
                output,
                (1, 1),
                &commands,
                |pixels| {
                    pixels.extend_from_slice(&[0, 0, 0, 255]);
                    frames += 1;
                    Ok(true)
                },
                |_| {},
            )
        })
        .unwrap();
        let mut gif = ::gif::DecodeOptions::new()
            .read_info(fs::File::open(path).unwrap())
            .unwrap();
        assert!(gif.read_next_frame().unwrap().is_some());
        assert!(gif.read_next_frame().unwrap().is_none());
        assert_eq!(frames, 1);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn source_failure_during_recording_discards_the_incomplete_file() {
        let dir = tempfile::tempdir().unwrap();
        let (_stop, commands) = mpsc::channel();
        let mut first = true;
        let error = crate::storage::save_gif(dir.path(), |output| {
            write_frames(
                output,
                (1, 1),
                &commands,
                |pixels| {
                    anyhow::ensure!(std::mem::take(&mut first), "Исходный дисплей отключён");
                    pixels.extend_from_slice(&[0, 0, 0, 255]);
                    Ok(true)
                },
                |_| {},
            )
        })
        .unwrap_err();

        assert!(format!("{error:#}").contains("Исходный дисплей отключён"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

        let (stop, commands) = mpsc::channel();
        stop.send(Instant::now()).unwrap();
        let path = crate::storage::save_gif(dir.path(), |output| {
            write_frames(
                output,
                (1, 1),
                &commands,
                |pixels| {
                    pixels.extend_from_slice(&[0, 0, 0, 255]);
                    Ok(true)
                },
                |_| {},
            )
        })
        .unwrap();
        assert!(
            ::gif::Decoder::new(fs::File::open(path).unwrap())
                .unwrap()
                .read_next_frame()
                .unwrap()
                .is_some()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn stopping_before_first_live_frame_waits_through_empty_polls() {
        let (stop, commands) = mpsc::channel();
        stop.send(Instant::now()).unwrap();
        let mut bytes = Vec::new();
        let mut polls = 0;
        let started = Cell::new(None);
        let last_empty_poll = Cell::new(None);
        let before_live_sample = Cell::new(None);
        write_frames(
            &mut bytes,
            (1, 1),
            &commands,
            |pixels| {
                assert!(started.get().is_none());
                polls += 1;
                if polls < 3 {
                    last_empty_poll.set(Some(Instant::now()));
                    return Ok(false);
                }
                before_live_sample.set(Some(Instant::now()));
                pixels.extend_from_slice(&[255, 0, 0, 255]);
                Ok(true)
            },
            |first| started.set(Some(first)),
        )
        .unwrap();

        let mut decoder = ::gif::Decoder::new(bytes.as_slice()).unwrap();
        let started = started.into_inner().unwrap();
        assert!(started >= last_empty_poll.into_inner().unwrap());
        assert!(started <= before_live_sample.into_inner().unwrap());
        assert_eq!(polls, 3);
        assert_eq!(decoder.read_next_frame().unwrap().unwrap().delay, 1);
        assert!(decoder.read_next_frame().unwrap().is_none());
    }

    #[test]
    fn empty_polls_extend_the_previous_frame_and_keep_a_change_just_before_stop() {
        let (stop, commands) = mpsc::channel();
        let mut bytes = Vec::new();
        let started = Cell::new(None::<Instant>);
        let mut pause = None;
        write_frames(
            &mut bytes,
            (1, 1),
            &commands,
            |pixels| {
                let Some(first) = started.get() else {
                    pixels.extend_from_slice(&[255, 0, 0, 255]);
                    return Ok(true);
                };
                let elapsed = first.elapsed();
                if elapsed < Duration::from_secs(2) {
                    return Ok(false);
                }
                pixels.clear();
                pixels.extend_from_slice(&[0, 0, 255, 255]);
                pause = Some(elapsed);
                stop.send(Instant::now())?;
                Ok(true)
            },
            |first| started.set(Some(first)),
        )
        .unwrap();

        let mut options = ::gif::DecodeOptions::new();
        options.set_color_output(::gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(bytes.as_slice()).unwrap();
        let first = decoder.read_next_frame().unwrap().unwrap();
        let delay = Duration::from_millis(u64::from(first.delay) * 10);
        assert!(delay.abs_diff(pause.unwrap()) <= Duration::from_millis(20));
        assert_eq!(&*first.buffer, &[255, 0, 0, 255]);
        let last = decoder.read_next_frame().unwrap().unwrap();
        assert_eq!(&*last.buffer, &[0, 0, 255, 255]);
        assert!(decoder.read_next_frame().unwrap().is_none());
        assert_eq!(decoder.repeat(), ::gif::Repeat::Infinite);
    }

    #[test]
    fn a_stop_before_a_racing_failed_sample_keeps_the_previous_frame() {
        let (stop, commands) = mpsc::channel();
        let mut bytes = Vec::new();
        let mut first = true;
        let stopped_at = Instant::now();
        write_frames(
            &mut bytes,
            (1, 1),
            &commands,
            |pixels| {
                if std::mem::take(&mut first) {
                    pixels.extend_from_slice(&[0, 0, 0, 255]);
                    return Ok(true);
                }
                stop.send(stopped_at)?;
                anyhow::bail!("Исходный дисплей отключён");
            },
            |_| {},
        )
        .unwrap();
        let mut gif = ::gif::Decoder::new(bytes.as_slice()).unwrap();
        assert!(gif.read_next_frame().unwrap().is_some());
        assert!(gif.read_next_frame().unwrap().is_none());
    }
}

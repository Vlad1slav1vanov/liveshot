mod gif;

use anyhow::Result;
use std::{
    io::Write,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::Session;

const FRAME_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    #[default]
    Starting,
    Capturing,
    Finishing {
        exit_requested: bool,
    },
}

impl Stage {
    pub fn started(&mut self) {
        if *self == Self::Starting {
            *self = Self::Capturing;
        }
    }

    pub fn stop(&mut self, quit: bool) -> bool {
        if let Self::Finishing { exit_requested } = self {
            *exit_requested |= quit;
            return false;
        }
        *self = Self::Finishing {
            exit_requested: quit,
        };
        true
    }

    pub fn exit_requested(&self) -> bool {
        matches!(
            self,
            Self::Finishing {
                exit_requested: true
            }
        )
    }
}

fn write_frames(
    output: &mut dyn Write,
    (width, height): (u32, u32),
    stop: &Receiver<Instant>,
    mut read_frame: impl FnMut(&mut Vec<u8>) -> Result<()>,
    started: impl FnOnce(),
) -> Result<()> {
    let mut gif = gif::GifEncoder::new(output, width, height)?;
    let mut pixels = Vec::new();
    let first = Instant::now();
    read_frame(&mut pixels)?;
    gif.push_frame(&mut pixels, Duration::ZERO)?;
    started();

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
                frame?;
                gif.push_frame(&mut pixels, captured_at.duration_since(first))?;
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
    use std::{fs, sync::mpsc};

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
                    Ok(())
                },
                || {},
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
                    Ok(())
                },
                || {},
            )
        })
        .unwrap_err();

        assert!(format!("{error:#}").contains("Исходный дисплей отключён"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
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
                    return Ok(());
                }
                stop.send(stopped_at)?;
                anyhow::bail!("Исходный дисплей отключён");
            },
            || {},
        )
        .unwrap();
        let mut gif = ::gif::Decoder::new(bytes.as_slice()).unwrap();
        assert!(gif.read_next_frame().unwrap().is_some());
        assert!(gif.read_next_frame().unwrap().is_none());
    }
}

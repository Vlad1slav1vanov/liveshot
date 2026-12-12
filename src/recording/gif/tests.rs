use super::*;
use crate::recording::Stage;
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
            &Effects::default(),
            |pixels| {
                pixels.extend_from_slice(&[0, 0, 0, 255]);
                frames += 1;
                Ok(true)
            },
            |_| {},
        )
        .map(drop)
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
            &Effects::default(),
            |pixels| {
                anyhow::ensure!(std::mem::take(&mut first), "Исходный дисплей отключён");
                pixels.extend_from_slice(&[0, 0, 0, 255]);
                Ok(true)
            },
            |_| {},
        )
        .map(drop)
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
            &Effects::default(),
            |pixels| {
                pixels.extend_from_slice(&[0, 0, 0, 255]);
                Ok(true)
            },
            |_| {},
        )
        .map(drop)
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
    let started = Cell::new(false);
    let accepted = Cell::new(None);
    write_frames(
        &mut bytes,
        (1, 1),
        &commands,
        &Effects::default(),
        |pixels| {
            assert!(!started.get());
            polls += 1;
            if polls < 3 {
                return Ok(false);
            }
            pixels.extend_from_slice(&[255, 0, 0, 255]);
            accepted.set(Some(Instant::now()));
            Ok(true)
        },
        |first| {
            assert!(first >= accepted.get().unwrap());
            started.set(true);
        },
    )
    .unwrap();

    let mut decoder = ::gif::Decoder::new(bytes.as_slice()).unwrap();
    assert!(started.get());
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
        &Effects::default(),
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
        &Effects::default(),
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

#[test]
fn first_frame_timeout_cannot_publish_an_empty_gif() {
    let dir = tempfile::tempdir().unwrap();
    let result = crate::storage::save_gif(dir.path(), |_output| {
        first_frame(Instant::now(), || Ok(false)).map(drop)
    });
    assert!(result.unwrap_err().to_string().contains("GIF"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

use super::*;
use std::{fs, io};

#[test]
#[ignore = "measure synthetic 1080p and 4K clips in release mode"]
fn measure_recording_effects() -> Result<()> {
    for scene in crate::recording::paint::Scene::cases() {
        let mut pixels = Vec::new();
        let mut bytes = Vec::new();
        let start = Instant::now();
        let mut encoder = GifEncoder::new(&mut bytes, scene.width, scene.height)?;
        for ms in (0..1000).step_by(100) {
            let (at, sample) = scene.frame(ms, &mut pixels);
            encoder.push_capture(&mut pixels, true, &sample, at, scene.first)?;
        }
        let duration = Duration::from_secs(1);
        assert_eq!(encoder.finish(duration)?, duration);
        scene.report("GIF", bytes.len() as u64, start.elapsed());

        let mut decoded = gif::Decoder::new(bytes.as_slice())?;
        for _ in 0..10 {
            assert_eq!(decoded.read_next_frame()?.unwrap().delay, 10);
        }
        assert!(decoded.read_next_frame()?.is_none());
    }
    Ok(())
}

#[test]
fn idle_capture_encodes_two_clicks_fade_and_switches_without_leaving_trails() {
    use crate::recording::effects::Click;

    let first = Instant::now();
    let mut bytes = Vec::new();
    let mut encoder = GifEncoder::new(&mut bytes, 601, 401).unwrap();
    let clean = [0, 0, 0, 255].repeat(601 * 401);
    let mut pixels = clean.clone();
    // Only the first poll delivers pixels. The rest simulate a static desktop.
    for ms in (0..2000).step_by(100) {
        let at = first + Duration::from_millis(ms);
        let mut sample = Sample {
            scale: 1.0,
            ..Default::default()
        };
        if (100..500).contains(&ms) {
            for time in [20, 40] {
                sample.clicks.push(Click {
                    position: (200, 200),
                    at: first + Duration::from_millis(time),
                });
            }
        }
        if (600..800).contains(&ms) || ms == 1900 {
            sample.pointer = Some((600, 400));
        }
        if ms == 600 {
            sample.clicks.push(Click {
                position: (600, 400),
                at,
            });
        }
        encoder
            .push_capture(&mut pixels, ms == 0, &sample, at, first)
            .unwrap();
    }
    assert_eq!(
        encoder.finish(Duration::from_secs(2)).unwrap(),
        Duration::from_secs(2)
    );

    let mut canvas = clean.clone();
    for _ in 0..2 {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(bytes.as_slice()).unwrap();
        assert_eq!((decoder.width(), decoder.height()), (601, 401));
        let mut cs = 0;
        let mut times = Vec::new();
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            for (dy, row) in frame
                .buffer
                .chunks_exact(usize::from(frame.width) * 4)
                .enumerate()
            {
                let offset = ((usize::from(frame.top) + dy) * 601 + usize::from(frame.left)) * 4;
                canvas[offset..offset + row.len()].copy_from_slice(row);
            }
            let red = |x: usize, y: usize| canvas[(y * 601 + x) * 4];
            match cs {
                0 | 50 | 80 => assert_eq!(canvas, clean),
                10 => {
                    assert!(red(211, 200) > 160 && red(217, 200) > 160);
                    assert_eq!(red(214, 200), 0);
                }
                60 => assert!(red(592, 400) > 190),
                70 | 190 => {
                    assert!(red(600, 400) > 60);
                    assert_eq!(red(592, 400), red(600, 400));
                }
                _ => {}
            }
            times.push(cs);
            cs += frame.delay;
        }
        assert_eq!(times, [0, 10, 20, 30, 40, 50, 60, 70, 80, 190]);
        assert_eq!(cs, 200);
        assert_eq!(decoder.repeat(), Repeat::Infinite);
    }
}

#[test]
fn playback_preserves_movement_pause_missed_frame_and_stop_time() {
    const WIDTH: u32 = 4;
    const HEIGHT: u32 = 2;
    let dir = tempfile::tempdir().unwrap();
    let path = crate::storage::save_gif(dir.path(), |out| {
        let mut gif = GifEncoder::new(out, WIDTH, HEIGHT)?;
        let mut rgba = Vec::new();
        for (millis, cursor_x) in [(13, 0), (161, 1), (600, 1), (1800, 1), (2167, 2), (2466, 3)] {
            rgba.clear();
            for pixel in 0..WIDTH * HEIGHT {
                let red = if pixel == cursor_x { 255 } else { 0 };
                rgba.extend_from_slice(&[red, 0, 0, 255]);
            }
            gif.push_frame(&mut rgba, Duration::from_millis(millis))?;
        }
        gif.finish(Duration::from_millis(2548)).map(drop)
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
fn published_duration_matches_encoded_delays_including_rounding_and_long_holds() {
    let mut bytes = Vec::new();
    let mut encoder = GifEncoder::new(&mut bytes, 1, 1).unwrap();
    for (millis, red) in [(0, 0), (1, 1), (100, 1), (655_550, 2)] {
        encoder
            .push_frame(&mut vec![red, 0, 0, 255], Duration::from_millis(millis))
            .unwrap();
    }
    let duration = encoder.finish(Duration::from_millis(655_550)).unwrap();
    let mut decoded = gif::Decoder::new(bytes.as_slice()).unwrap();
    let mut delays = Vec::new();
    while let Some(frame) = decoded.read_next_frame().unwrap() {
        delays.push(frame.delay);
    }
    assert_eq!(delays, [u16::MAX, 20, 1]);
    assert_eq!(
        duration,
        Duration::from_millis(delays.into_iter().map(u64::from).sum::<u64>() * 10)
    );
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
        encoder.finish(Duration::from_millis(100)).map(drop)
    })
    .unwrap_err();

    let message = format!("{error:#}");
    assert!(message.contains(dir.path().to_str().unwrap()));
    assert!(message.contains("Не удалось завершить запись GIF"));
    assert!(message.contains("disk full"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    assert_eq!(fs::read(existing).unwrap(), b"previous recording");
}

#[test]
fn changed_regions_restore_cursor_background_across_loops_and_a_discarded_frame() {
    let (w, h) = (64, 48);
    let mut bytes = Vec::new();
    let mut encoder = GifEncoder::new(&mut bytes, w, h).unwrap();
    let mut expected = Vec::new();
    for (ms, x) in [
        (0, Some(0)),
        (100, Some(8)),
        (200, None),
        (300, Some(15)),
        (301, Some(21)),
        (400, Some(24)),
    ] {
        let mut image = [0, 24, 213, 255].repeat((w * h) as usize);
        if let Some(x) = x {
            let i = (10 * w as usize + x) * 4;
            image[i..i + 4].copy_from_slice(&[255, 9, 7, 255]);
        }
        if ms != 300 {
            expected.push(image.clone());
        }
        encoder
            .push_frame(&mut image, Duration::from_millis(ms))
            .unwrap();
    }
    assert_eq!(
        encoder.finish(Duration::from_millis(500)).unwrap(),
        Duration::from_millis(500)
    );
    let mut canvas = vec![0u8; (w * h * 4) as usize];
    for _ in 0..2 {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(bytes.as_slice()).unwrap();
        for (index, image) in expected.iter().enumerate() {
            let frame = decoder.read_next_frame().unwrap().unwrap();
            assert_eq!(frame.delay, 10);
            assert_eq!(frame.dispose, gif::DisposalMethod::Keep);
            assert_eq!(u32::from(frame.width) == w, index == 0 || index == 3);
            for (dy, row) in frame
                .buffer
                .chunks_exact(frame.width as usize * 4)
                .enumerate()
            {
                let start = ((dy + frame.top as usize) * w as usize + frame.left as usize) * 4;
                canvas[start..start + row.len()].copy_from_slice(row);
            }
            assert_eq!(&canvas, image);
        }
        assert!(decoder.read_next_frame().unwrap().is_none());
        assert_eq!(decoder.repeat(), Repeat::Infinite);
    }
}

#[test]
fn quantized_palette_and_full_scene_changes_use_whole_frames() {
    let mut bytes = Vec::new();
    let mut encoder = GifEncoder::new(&mut bytes, 96, 64).unwrap();
    let mut scene = [1, 2, 3, 255].repeat(96 * 64);
    for index in 0..4 {
        match index {
            1 => {
                for i in 0..400 {
                    let p = ((i / 20) * 96 + i % 20) * 4;
                    scene[p..p + 4].copy_from_slice(&[i as u8, (i >> 8) as u8, 4, 255]);
                }
            }
            2 => scene[0] = 255,
            3 => scene.fill(255),
            _ => {}
        }
        encoder
            .push_frame(&mut scene.clone(), Duration::from_millis(index * 100))
            .unwrap();
    }
    encoder.finish(Duration::from_millis(400)).unwrap();
    let mut decoded = gif::Decoder::new(bytes.as_slice()).unwrap();
    for _ in 0..4 {
        let f = decoded.read_next_frame().unwrap().unwrap();
        assert_eq!((f.width, f.height), (96, 64));
    }
}

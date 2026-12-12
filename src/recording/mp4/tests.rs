use super::*;
use audio::RATE;
use std::{fs, path::PathBuf, sync::mpsc, thread};
use tiny_skia::{IntRect, IntSize};

#[test]
fn cancelling_before_or_during_the_first_frame_leaves_no_file() {
    let temp = tempfile::tempdir().unwrap();
    for early in [true, false] {
        let (stop, commands) = mpsc::channel();
        if early {
            stop.send(Instant::now()).unwrap();
        }
        let error = storage::save_video(temp.path(), |path| {
            fs::write(path, b"partial")?;
            wait_for_picture(&commands, Instant::now() + Duration::from_secs(1), || {
                assert!(!early);
                stop.send(Instant::now())?;
                Ok(true)
            })
        })
        .unwrap_err();
        assert!(error.is::<Cancelled>());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }
}

#[test]
fn first_frame_timeout_and_source_error_do_not_start_the_clock() {
    let (_stop, commands) = mpsc::channel();
    let timeout = wait_for_picture(&commands, Instant::now(), || Ok(false)).unwrap_err();
    assert!(timeout.to_string().contains("первый кадр"));
    let error = wait_for_picture(&commands, Instant::now(), || {
        anyhow::bail!("Микрофон недоступен")
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "Микрофон недоступен");
    let mut accepted = None;
    let first = wait_for_picture(&commands, Instant::now() + Duration::from_secs(1), || {
        accepted = Some(Instant::now());
        Ok(true)
    })
    .unwrap();
    assert!(first >= accepted.unwrap());
}

#[test]
fn preview_uses_encoded_size_opaque_rgb_and_bounded_dimensions() {
    let mut frame = frame::Frame::new(IntSize::from_wh(601, 401).unwrap(), None).unwrap();
    assert_eq!((frame.size.width(), frame.size.height()), (602, 402));
    for pixel in frame.pixels.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[0x21, 0x32, 0xc0, 0]);
    }
    let preview = preview_frame(&frame).unwrap();
    assert_eq!((preview.width(), preview.height()), (135, 90));
    assert!(
        preview
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [0xc0, 0x32, 0x21, 255])
    );
}

fn outputs() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = std::env::var_os("LIVESHOT_VIDEO_TEST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.path().into());
    fs::create_dir_all(&path).unwrap();
    (dir, path)
}

#[test]
fn native_encoder_writes_h264_and_optional_aac_with_known_frames() {
    #[cfg(windows)]
    let _com = platform::Apartment::new().unwrap();
    let (_temp, dir) = outputs();
    let size = IntSize::from_wh(128, 96).unwrap();
    let clips = [false, true].map(|audio| {
        let (path, ()) = storage::save_video(&dir, |path| {
            let mut writer = platform::Writer::new(path, size, audio)?;
            let mut pixels = vec![0; 128 * 96 * 4];
            for index in 0..30 {
                let bgra = if index < 15 {
                    [0, 0, 240, 255]
                } else {
                    [240, 0, 0, 255]
                };
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel.copy_from_slice(&bgra);
                }
                let pts = index * SECOND / 30;
                writer.video(&pixels, pts, (index + 1) * SECOND / 30 - pts)?;
                if audio {
                    let samples: Vec<_> = (0..1600)
                        .map(|i| {
                            let time = ((index * 1600 + i) as f64) / RATE as f64;
                            let s = ((time * 440. * std::f64::consts::TAU).sin() * 12000.) as i16;
                            [s, s]
                        })
                        .collect();
                    writer.audio(&samples, index * 1600)?;
                }
            }
            writer.finish(SECOND)
        })
        .unwrap();
        let data = fs::read(&path).unwrap();
        assert!(data.windows(4).any(|s| s == b"avc1"));
        assert_eq!(data.windows(4).any(|s| s == b"mp4a"), audio);
        eprintln!("synthetic audio={audio} {}", path.display());
        path
    });
    assert_ne!(clips[0], clips[1]);
    #[cfg(windows)]
    platform::verify_controls(&clips).unwrap();
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("xcrun")
            .arg("swift")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/verify_macos_control.swift"
            ))
            .args(clips)
            .status()
            .expect("run the AVFoundation control decoder");
        assert!(
            status.success(),
            "AVFoundation failed to decode the control clips"
        );
    }
}

#[test]
#[ignore = "requires a desktop with explicit screen and audio capture access"]
fn live_display_and_region_in_each_audio_mode() {
    let (_temp, dir) = outputs();
    let display = Target::at_cursor().unwrap().display;
    for (region, show_cursor) in [(false, true), (true, true), (false, false), (true, false)] {
        for microphone in [false, true] {
            for system in [false, true] {
                let target = Target {
                    #[cfg(windows)]
                    display: display.clone(),
                    #[cfg(target_os = "macos")]
                    display,
                    expected_size: None,
                    selection: region.then(|| IntRect::from_xywh(0, 0, 601, 401).unwrap()),
                };
                let (stop, rx) = mpsc::channel();
                let saved = save(
                    target,
                    Options {
                        audio: AudioSources { microphone, system },
                        show_cursor,
                        preview: true,
                    },
                    &dir,
                    &rx,
                    |_| {
                        thread::spawn(move || {
                            thread::sleep(Duration::from_secs(2));
                            let _ = stop.send(Instant::now());
                        });
                    },
                )
                .unwrap();
                assert!(saved.interrupted.is_none(), "{:?}", saved.interrupted);
                assert!(saved.preview.is_some());
                assert!(saved.duration >= Duration::from_secs(2));
                if region {
                    assert_eq!(saved.size, (602, 402));
                }
                eprintln!(
                    "live region={region} cursor={show_cursor} microphone={microphone} system={system} {}",
                    saved.path.display()
                );
            }
        }
    }
}

#[test]
fn stationary_desktop_and_missed_frames_keep_the_wall_clock_timeline() {
    let mut index = 0;
    for tick in 1..=300 {
        index = next_frame_index(index, tick * SECOND / 30);
        assert_eq!(index, tick);
    }
    assert_eq!(index * SECOND / 30, 10 * SECOND);
    assert_eq!(next_frame_index(index, 12 * SECOND), 360);
}

#[test]
fn source_loss_publishes_aligned_fragment_with_metadata_without_preview() {
    struct Interrupted {
        image: Frame,
        polls: u32,
    }
    impl Pictures for Interrupted {
        fn frame(&mut self) -> &mut Frame {
            &mut self.image
        }
        fn poll(&mut self, _mixer: &mut Mixer) -> Result<bool> {
            self.polls += 1;
            anyhow::ensure!(self.polls <= 3, "Монитор отключён");
            Ok(self.polls == 1)
        }
    }
    #[cfg(windows)]
    let _com = platform::Apartment::new().unwrap();
    let (_temp, dir) = outputs();
    let (_stop, commands) = mpsc::channel();
    let (path, encoded) = storage::save_video(&dir, |path| {
        let source = Interrupted {
            image: Frame::new(IntSize::from_wh(601, 401).unwrap(), None)?,
            polls: 0,
        };
        encode(
            source,
            Options {
                audio: AudioSources {
                    microphone: false,
                    system: false,
                },
                show_cursor: true,
                preview: false,
            },
            path,
            &commands,
            |_| {},
        )
    })
    .unwrap();
    let saved = encoded.published(path);
    assert_eq!(saved.size, (602, 402));
    assert!(saved.preview.is_none());
    assert_eq!(saved.interrupted.as_deref(), Some("Монитор отключён"));
    assert!(saved.duration >= Duration::from_millis(100));
    assert!(
        fs::read(&saved.path)
            .unwrap()
            .windows(4)
            .any(|s| s == b"avc1")
    );
    eprintln!("fragment {:?} {}", saved.duration, saved.path.display());
}

use super::*;
use std::fs;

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
    for region in [false, true] {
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
                let (path, reason) = storage::save_video(&dir, |path| {
                    record(
                        target,
                        AudioSources { microphone, system },
                        path,
                        &rx,
                        || {
                            thread::spawn(move || {
                                thread::sleep(Duration::from_secs(2));
                                let _ = stop.send(Instant::now());
                            });
                        },
                    )
                })
                .unwrap();
                assert!(reason.is_none(), "{reason:?}");
                eprintln!(
                    "live region={region} microphone={microphone} system={system} {}",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn old_worker_result_cannot_take_a_retried_session_and_stops_are_coalesced() {
    let (observed, results) = mpsc::channel();
    let mut active = Some(Session::spawn(1, |_| {}).unwrap());
    active.take_if(|session| session.id == 1).unwrap().join();
    active = Some(
        Session::spawn(2, move |commands| {
            commands.recv().unwrap();
            observed.send(commands.try_recv().is_err()).unwrap();
        })
        .unwrap(),
    );
    assert!(active.take_if(|session| session.id == 1).is_none());
    let session = active.as_mut().unwrap();
    session.stop(false);
    session.stop(false);
    session.stop(true);
    session.stage.started();
    assert!(session.stage.exit_requested());
    active.take_if(|session| session.id == 2).unwrap().join();
    assert!(results.recv().unwrap());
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

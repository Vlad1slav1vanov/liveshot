use super::*;
use crate::{
    recording::{Format, Worker},
    settings::{AudioSources, Settings},
};
use std::{sync::mpsc, time::Duration};

#[test]
fn only_a_matching_stop_button_hotkey_or_quit_can_stop() {
    use Command::*;
    for gif in [true, false] {
        for from_menu in [true, false] {
            for cmd in [
                Area,
                Full,
                VideoArea,
                Settings,
                ToggleAudio(crate::model::AudioInput::Microphone),
            ] {
                assert!(!stops(cmd, from_menu, gif));
            }
            assert!(stops(Quit, from_menu, gif));
            assert_eq!(stops(StopGif, from_menu, gif), gif);
            assert_eq!(stops(StopVideo, from_menu, gif), !gif);
            assert_eq!(stops(Gif, from_menu, gif), gif && !from_menu);
            assert_eq!(stops(Video, from_menu, gif), !gif && !from_menu);
        }
    }
}

fn pending(format: Format, settings: &Settings, now: Instant) -> Run {
    Run::new(
        21,
        Source::Controlled(format),
        Placement::new(2, None),
        settings,
        now,
    )
}

fn playing(format: Format, settings: &Settings) -> (Run, mpsc::Receiver<bool>) {
    let (sender, events) = mpsc::channel();
    let mut run = pending(format, settings, Instant::now());
    assert_eq!(run.clock.stage, Stage::Starting);
    run.launch(|id, _, _| {
        Worker::spawn(
            id,
            move |commands| {
                commands.recv()?;
                sender.send(commands.recv().is_err())?;
                anyhow::bail!("stopped")
            },
            |_, _| {},
        )
    })
    .unwrap();
    (run, events)
}

#[test]
fn countdown_cancel_hotkey_and_quit_drop_the_pending_run_before_launch() {
    let start = Instant::now();
    for format in [Format::Gif, Format::Mp4] {
        let gif = format == Format::Gif;
        let key = if gif { Command::Gif } else { Command::Video };
        let button = if gif {
            Command::StopGif
        } else {
            Command::StopVideo
        };
        for delay in [3, 5] {
            for (command, menu) in [(button, true), (key, false), (Command::Quit, true)] {
                let mut run = pending(
                    format,
                    &Settings {
                        countdown: delay,
                        ..Default::default()
                    },
                    start,
                );
                let deadline = start + Duration::from_secs(delay.into());
                assert_eq!(
                    run.clock.advance(deadline - Duration::from_millis(1)),
                    Some(deadline)
                );
                let mut active = Recording::Active(Box::new(run));
                assert_eq!(active.monitor_id(), Some(2));
                assert!(stops(command, menu, gif));
                assert!(active.cancel_countdown());
                assert!(!active.cancel_countdown());
                assert!(active.is_idle());
                assert!(!active.owns(SessionId { number: 21, format }));
                assert_eq!(active.monitor_id(), None);
            }
        }
    }
}

#[test]
fn late_or_wrong_format_events_do_not_finish_another_session() {
    for format in [Format::Gif, Format::Mp4] {
        let (run, commands) = playing(format, &Settings::default());
        let mut active = Recording::Active(Box::new(run));
        assert!(!active.cancel_countdown());
        assert!(!active.owns(SessionId { number: 20, format }));
        let other = if format == Format::Gif {
            Format::Mp4
        } else {
            Format::Gif
        };
        assert!(!active.owns(SessionId {
            number: 21,
            format: other
        }));
        assert!(active.owns(SessionId { number: 21, format }));
        let Recording::Active(run) = &mut active else {
            unreachable!()
        };
        run.stop(false);
        assert!(!active.finish());
        assert!(commands.recv().unwrap());
        assert!(active.is_idle());
        assert!(!active.owns(SessionId { number: 21, format }));
        assert!(active.status().is_none());
    }
}

#[test]
fn stop_and_quit_share_one_completion_even_before_first_frame() {
    for format in [Format::Gif, Format::Mp4] {
        for quit_first in [true, false] {
            let (mut run, commands) = playing(format, &Settings::default());
            run.stop(quit_first);
            run.stop(!quit_first);
            assert!(run.accept(SessionId { number: 21, format }, Instant::now()));
            assert_eq!(
                run.clock.stage,
                Stage::Finishing {
                    exit_requested: true
                }
            );
            assert!(run.clock.advance(Instant::now()).is_none());
            assert!(Recording::Active(Box::new(run)).finish());
            assert!(commands.recv().unwrap());
        }
    }
}

#[test]
fn status_tracks_first_frame_and_frozen_audio_not_next_preferences() {
    let first = Instant::now() + Duration::from_secs(2);
    for format in [Format::Gif, Format::Mp4] {
        for microphone in [true, false] {
            for system in [true, false] {
                let original = AudioSources { microphone, system };
                let mut profile = Settings {
                    audio: original,
                    ..Default::default()
                };
                let (mut run, commands) = playing(format, &profile);
                assert_eq!(run.status(first).timer, None);
                run.accept(SessionId { number: 21, format }, first);
                profile.audio.system = !system;
                let status = run.status(first + Duration::from_secs(65));
                assert_eq!(status.audio, (format == Format::Mp4).then_some(original));
                assert_eq!(status.timer.as_deref(), Some("01:05"));
                run.stop(false);
                assert!(!Recording::Active(Box::new(run)).finish());
                assert!(commands.recv().unwrap());
            }
        }
    }
}

#[test]
fn mp4_freezes_mix_settings_before_countdown_and_captures_next_profile() {
    let now = Instant::now();
    let mut settings = Settings {
        countdown: 3,
        system_volume: 50,
        ..Settings::default()
    };
    let initial = settings.audio_mix();
    let mut run = pending(Format::Mp4, &settings, now);
    settings.mic_cleanup = false;
    settings.system_volume = 20;
    run.launch(|_, _, options| {
        assert_eq!(options.audio_mix, initial);
        anyhow::bail!("simulation stops after asserting the frozen options")
    })
    .unwrap_err();
    settings.mic_volume = 80;
    let next = settings.audio_mix();
    let mut run = pending(Format::Mp4, &settings, now);
    run.launch(|_, _, options| {
        assert_eq!(options.audio_mix, next);
        anyhow::bail!("simulation stops after asserting the new options")
    })
    .unwrap_err();
}

#[test]
fn format_and_cursor_are_frozen_before_launch_and_failure_keeps_editor() {
    for format in [Format::Gif, Format::Mp4] {
        for show_cursor in [true, false] {
            let mut profile = Settings {
                show_cursor,
                ..Default::default()
            };
            let mut run = pending(format, &profile, Instant::now());
            profile.show_cursor = !show_cursor;
            let result = run.launch(|id, _, options| {
                assert_eq!(id.format, format);
                assert_ne!(profile.show_cursor, options.show_cursor);
                assert_eq!(options.show_cursor, show_cursor);
                anyhow::bail!("display changed")
            });
            assert!(result.is_err());
            assert!(run.restore_on_error());
        }
    }
}

#[test]
fn only_first_picture_from_own_worker_releases_hidden_editor() {
    for format in [Format::Gif, Format::Mp4] {
        let (mut run, commands) = playing(format, &Settings::default());
        let first = Instant::now();
        assert!(!run.accept(SessionId { number: 20, format }, first));
        assert!(run.restore_on_error());
        assert!(run.accept(SessionId { number: 21, format }, first));
        assert!(!run.restore_on_error());
        assert!(!run.accept(SessionId { number: 21, format }, first));
        run.stop(false);
        assert!(!run.restore_on_error());
        assert!(!Recording::Active(Box::new(run)).finish());
        assert!(commands.recv().unwrap());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn rejected_display_check_preserves_original_selection_and_annotated_pixels() {
    use crate::{
        capture::Capture,
        editor::{EditAction, Editor, Tool},
        graphics::fonts::Fonts,
        model::Point,
        recording::gif::Region,
    };
    use tiny_skia::{IntSize, Pixmap};
    let mut editor = Editor::new(Capture {
        pixels: Pixmap::new(720, 480).unwrap(),
        display: Some(Display::Mac(2)),
        selected: false,
    });
    let mut fonts = Fonts::default();
    editor.press(Point::new(24., 20.), 6.);
    editor.release(Point::new(625., 421.));
    let rect = editor.rect.unwrap();
    let empty = editor.export(&mut fonts).unwrap();
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(50., 110.), 6.);
    editor.release(Point::new(160., 300.));
    let marked = editor.export(&mut fonts).unwrap();
    assert_ne!(empty, marked);
    for mode in [CaptureMode::Gif, CaptureMode::Video] {
        editor.set_mode(mode);
        let source = if mode == CaptureMode::Gif {
            Source::Gif(Region::new(&editor.frame, rect).unwrap())
        } else {
            Source::Video(Target::region(&editor.frame, rect).unwrap())
        };
        let mut run = Run::new(
            23,
            source,
            Placement::new(2, Some(rect)),
            &Settings::default(),
            Instant::now(),
        );
        let error = run
            .launch(|id, source, _| {
                assert_eq!(
                    id.format,
                    if mode == CaptureMode::Gif {
                        Format::Gif
                    } else {
                        Format::Mp4
                    }
                );
                if let Source::Video(mut target) = source {
                    target.fix_display_size(IntSize::from_wh(710, 480).unwrap())?;
                }
                anyhow::bail!("Изменился размер дисплея")
            })
            .unwrap_err();
        assert!(error.to_string().contains("размер дисплея"));
        assert!(run.restore_on_error());
        assert_eq!(editor.rect, Some(rect));
        assert!(editor.can_start(mode));
        editor.set_mode(CaptureMode::Snapshot);
        assert_eq!(editor.export(&mut fonts).unwrap(), marked);
    }
}

#[test]
fn highlight_saved_before_recording_keeps_the_audio_choice_and_survives_reload() {
    use crate::settings::ProfileChange::HighlightCursor;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    let mut profile = Settings::default();
    profile.audio.microphone = true;
    let mut recording = Recording::Idle;

    recording
        .save_preference(&mut profile, &path, HighlightCursor)
        .unwrap();
    let expected = profile.clone();
    assert!(expected.highlight_cursor && expected.audio.microphone);
    assert!(recording.is_idle());
    assert_eq!(Settings::load(&path).unwrap(), expected);
    assert!(
        recording
            .save_preference(&mut profile, tmp.path(), HighlightCursor)
            .is_err()
    );
    assert_eq!(profile, expected);
}

#[test]
fn effect_commit_is_shared_with_the_worker_only_on_success_and_during_capture() {
    use crate::settings::ProfileChange::{Cursor, HighlightCursor, ShowClicks};
    for format in [Format::Gif, Format::Mp4] {
        for cursor in [false, true] {
            let mut profile = Settings {
                show_cursor: cursor,
                ..Default::default()
            };
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path().join("settings.json");
            let mut run = pending(format, &profile, Instant::now());
            let (send, receive) = mpsc::channel();
            run.launch(|id, _, options| {
                Worker::spawn(
                    id,
                    move |stop| {
                        // Both the click state and the stop channel belong to this session.
                        send.send(options.effects)?;
                        stop.recv()?;
                        assert!(stop.recv().is_err());
                        anyhow::bail!("stopped")
                    },
                    |_, _| {},
                )
            })
            .unwrap();
            let worker = receive.recv().unwrap();
            let mut active = Recording::Active(Box::new(run));
            assert!(
                active
                    .save_preference(&mut profile, &path, HighlightCursor)
                    .is_err()
            );
            assert!(!path.exists());
            let Recording::Active(run) = &mut active else {
                unreachable!()
            };
            assert!(run.accept(SessionId { number: 21, format }, Instant::now()));
            active.save_preference(&mut profile, &path, Cursor).unwrap();
            assert_eq!(active.cursor(), Some(cursor));
            active
                .save_preference(&mut profile, &path, HighlightCursor)
                .unwrap();
            assert_eq!(worker.enabled(), (cursor, false));
            assert!(
                active
                    .save_preference(&mut profile, tmp.path(), HighlightCursor)
                    .is_err()
            );
            assert!(profile.highlight_cursor && Settings::load(&path).unwrap().highlight_cursor);
            assert_eq!(worker.enabled(), (cursor, false));
            if !cursor {
                active
                    .save_preference(&mut profile, &path, ShowClicks)
                    .unwrap();
                assert!(Settings::load(&path).unwrap().show_clicks);
                assert_eq!(worker.enabled(), (false, false));
            }
            let Recording::Active(run) = &mut active else {
                unreachable!()
            };
            run.stop(false);
            run.stop(false);
            assert!(
                active
                    .save_preference(&mut profile, &path, HighlightCursor)
                    .is_err()
            );
            assert_eq!(worker.enabled(), (false, false));
            assert!(!active.finish());
            assert!(Settings::load(&path).unwrap().highlight_cursor);
        }
    }
}

#[test]
fn worker_failure_releases_effect_state_without_a_stop_request() {
    for format in [Format::Gif, Format::Mp4] {
        let profile = Settings {
            highlight_cursor: true,
            ..Default::default()
        };
        let mut run = pending(format, &profile, Instant::now());
        let effects = run.controls.effects.clone();
        run.launch(|id, _, _| Worker::spawn(id, |_| anyhow::bail!("lost display"), |_, _| {}))
            .unwrap();
        assert!(run.accept(SessionId { number: 21, format }, Instant::now()));
        assert_eq!(effects.enabled(), (true, false));
        assert!(!Recording::Active(Box::new(run)).finish());
        assert_eq!(effects.enabled(), (false, false));
    }
}

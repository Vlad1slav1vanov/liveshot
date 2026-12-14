use super::{
    State,
    availability::{Availability, Occupied},
    presentation::{self, Context},
};
use crate::{
    model::Command,
    recording::{Stage, Status},
    settings::{SHORTCUT_COUNT, SHORTCUTS, Settings},
};

fn context(busy: Occupied, status: Option<&Status>) -> Context {
    Context {
        gate: Availability {
            busy,
            status: status.cloned(),
            safe_settings: false,
            result: None,
        },
        automatic: true,
        audio: Default::default(),
        show_cursor: true,
        highlight_cursor: false,
        show_clicks: false,
        clicks_unavailable: false,
        conflict: false,
    }
}

fn update(menu: &mut State, busy: Occupied, status: Option<&Status>) {
    let labels = std::array::from_fn(|i| (SHORTCUTS[i].command() == Command::Gif).then_some("F8"));
    menu.sync(context(busy, status), labels, "", |_| Ok(()))
        .unwrap();
}

#[test]
fn unavailable_binding_keeps_gif_in_the_menu_without_advertising_a_key() {
    let mut ctx = context(Occupied::Free, None);
    ctx.automatic = false;
    ctx.gate.result = Some(1);
    ctx.conflict = true;
    let mut menu = State::default();
    menu.sync(ctx, [None; SHORTCUT_COUNT], "", |_| Ok(()))
        .unwrap();
    assert!(menu.accepts(menu.view.revision, Command::Gif));
    assert!(menu.accepts(menu.view.revision, Command::VideoArea));
    assert!(menu.accepts(menu.view.revision, Command::ShowResult));
    assert!(!menu.accepts(menu.view.revision, Command::AreaEdit));
    assert!(menu.view.rows.iter().any(|r| r.label == "Записать GIF"));
    assert!(
        menu.view
            .rows
            .iter()
            .any(|r| r.label.contains("проверьте сочетания"))
    );
    assert_eq!(
        menu.view
            .rows
            .iter()
            .filter(|r| r.label == "Пипетка")
            .count(),
        usize::from(cfg!(windows))
    );
}

#[test]
fn cursor_checkmark_reflects_the_profile_in_the_effects_group() {
    use Command::{ToggleCursor, ToggleHighlight};
    let labels = [None; SHORTCUT_COUNT];
    let mut menu = State::default();
    let mut ctx = context(Occupied::Free, None);
    ctx.show_cursor = Settings::default().show_cursor;
    menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();

    let rows = &menu.view.rows;
    let cursor = rows
        .iter()
        .position(|row| row.action == Some(ToggleCursor))
        .unwrap();
    assert_eq!(rows[cursor - 1].label, "GIF и видео");
    assert_eq!(rows[cursor].label, "Записывать курсор");
    assert_eq!(rows[cursor].checked, Some(true));
    assert_eq!(rows[cursor + 1].action, Some(ToggleHighlight));

    let revision = menu.view.revision;
    ctx.show_cursor = false;
    menu.sync(ctx, labels, "", |_| Ok(())).unwrap();
    assert!(!menu.accepts(revision, ToggleCursor));
    assert!(menu.accepts(menu.view.revision, ToggleCursor));
    let rows = &menu.view.rows;
    assert_eq!(rows[cursor].checked, Some(false));
    assert!(rows[cursor + 1].label.contains("приостановлены"));
    assert_eq!(rows[cursor + 2].action, Some(ToggleHighlight));
}

#[test]
fn cursor_save_failure_keeps_the_committed_checkmark_and_preserves_effects_on_retry() {
    use crate::{app::recording::Recording, controls::tray::View, settings::ProfileChange};

    let labels = [None; SHORTCUT_COUNT];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut profile = Settings {
        highlight_cursor: true,
        show_clicks: true,
        ..Default::default()
    };
    profile.write(&path).unwrap();
    let mut recording = Recording::default();
    let mut menu = State::default();
    let mut ctx = context(Occupied::Free, None);
    ctx.show_cursor = profile.show_cursor;
    ctx.highlight_cursor = profile.highlight_cursor;
    ctx.show_clicks = profile.show_clicks;
    menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();

    let error = recording
        .save_preference(&mut profile, dir.path(), ProfileChange::Cursor)
        .unwrap_err();
    menu.profile_error = format!("{error:#}");
    ctx.show_cursor = profile.show_cursor;
    menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    let checked = |view: &View| {
        view.rows
            .iter()
            .find(|row| row.action == Some(Command::ToggleCursor))
            .and_then(|row| row.checked)
    };
    assert_eq!(checked(&menu.view), Some(true));
    assert!(
        menu.view
            .rows
            .iter()
            .any(|row| row.label == menu.profile_error)
    );
    assert_eq!(profile, Settings::load(&path).unwrap());

    #[cfg(target_os = "macos")]
    {
        menu.invalidate();
        let mut published_checkmark = None;
        menu.sync(ctx, labels, "", |view| {
            published_checkmark = checked(view);
            Ok(())
        })
        .unwrap();
        assert_eq!(published_checkmark, Some(true));
    }

    recording
        .save_preference(&mut profile, &path, ProfileChange::Cursor)
        .unwrap();
    let saved = Settings::load(&path).unwrap();
    assert!(!saved.show_cursor && saved.highlight_cursor && saved.show_clicks);
}

#[test]
fn only_idle_starts_capture_and_only_current_session_can_stop() {
    use Command::*;
    let mut menu = State::default();
    for occupied in [
        Occupied::Free,
        Occupied::Waiting,
        Occupied::Editing,
        Occupied::Selecting,
        Occupied::Saving,
        Occupied::Binding,
        #[cfg(windows)]
        Occupied::Picker,
    ] {
        update(&mut menu, occupied, None);
        assert_eq!(
            context(occupied, None).gate.allows(VideoArea, false),
            occupied == Occupied::Free
        );
        for cmd in [
            Area,
            AreaEdit,
            Full,
            Gif,
            VideoArea,
            Video,
            #[cfg(windows)]
            PickColor,
        ] {
            assert_eq!(
                menu.accepts(menu.view.revision, cmd),
                occupied == Occupied::Free
            );
        }
        assert!(menu.accepts(menu.view.revision, Quit));
        assert!(!menu.accepts(menu.view.revision, StopGif));
        assert_eq!(
            menu.accepts(menu.view.revision, ToggleCursor),
            occupied != Occupied::Binding
        );
    }
    for is_gif in [true, false] {
        for stage in [
            Stage::Countdown(3),
            Stage::Starting,
            Stage::Capturing,
            Stage::Finishing {
                exit_requested: false,
            },
        ] {
            let mut status = Status {
                id: 5,
                is_gif,
                stage,
                timer: Some("01:05".into()),
                audio: None,
            };
            update(&mut menu, Occupied::Free, Some(&status));
            let rev = menu.view.revision;
            let stop = if is_gif { StopGif } else { StopVideo };
            assert_eq!(
                menu.accepts(rev, stop),
                !matches!(stage, Stage::Finishing { .. })
            );
            assert!(!menu.accepts(rev, if is_gif { StopVideo } else { StopGif }));
            assert!(!menu.accepts(rev, Area) && !menu.accepts(rev, Video));
            let gate = context(Occupied::Free, Some(&status)).gate;
            assert!(!gate.allows(VideoArea, false));
            assert_eq!(
                gate.allows(Video, false),
                !is_gif && !matches!(stage, Stage::Finishing { .. })
            );
            assert!(
                !context(Occupied::Free, Some(&status))
                    .gate
                    .allows(ToggleCursor, true)
            );
            assert!(
                menu.view
                    .rows
                    .iter()
                    .all(|row| row.action != Some(ToggleCursor))
            );
            if stage == Stage::Capturing {
                assert!(menu.view.title.contains("01:05"));
                assert_eq!(menu.view.rows[0].label.contains("F8"), is_gif);
                status.timer = None;
                update(&mut menu, Occupied::Free, Some(&status));
                assert!(menu.accepts(rev, stop));
                assert!(!menu.view.title.contains("01:05"));
            }
            status.id += 1;
            update(&mut menu, Occupied::Free, Some(&status));
            assert!(!menu.accepts(rev, stop));
        }
    }
}

#[test]
fn source_and_safe_display_are_checked_for_each_phase() {
    use Command::*;
    for is_gif in [true, false] {
        let (start, stop, other) = if is_gif {
            (Gif, StopGif, Video)
        } else {
            (Video, StopVideo, Gif)
        };
        for stage in [
            Stage::Countdown(3),
            Stage::Starting,
            Stage::Capturing,
            Stage::Finishing {
                exit_requested: false,
            },
        ] {
            let status = Status {
                id: 1,
                is_gif,
                stage,
                timer: None,
                audio: None,
            };
            let mut ctx = context(Occupied::Waiting, Some(&status));
            assert!(!ctx.gate.allows(start, true));
            assert!(!ctx.gate.allows(other, false));
            let stoppable = !matches!(stage, Stage::Finishing { .. });
            assert_eq!(ctx.gate.allows(start, false), stoppable);
            assert_eq!(ctx.gate.allows(stop, true), stoppable);
            for safe in [false, true] {
                ctx.gate.safe_settings = safe;
                for from_menu in [false, true] {
                    assert_eq!(
                        ctx.gate.allows(Settings, from_menu),
                        safe && stage == Stage::Capturing
                    );
                    assert!(ctx.gate.allows(Quit, from_menu));
                }
                let view = presentation::build(&ctx, [None; SHORTCUT_COUNT], "");
                for row in view.rows {
                    if let Some(cmd) = row.action {
                        assert_eq!(row.enabled, ctx.gate.allows(cmd, true));
                    }
                }
            }
        }
    }
}

#[test]
fn failed_publish_retries_without_rebuilding_or_accepting_old_actions() {
    let mut state = State::default();
    update(&mut state, Occupied::Free, None);
    let old = state.view.revision;
    let labels = [None; SHORTCUT_COUNT];
    let ctx = context(Occupied::Editing, None);
    state
        .sync(ctx.clone(), labels, "", |_| anyhow::bail!("shell refused"))
        .unwrap_err();
    assert!(!state.accepts(old, Command::Area));
    let mut updates = 0;
    for _ in 0..2 {
        state
            .sync(ctx.clone(), labels, "", |_| {
                updates += 1;
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(updates, 1);
    assert_eq!(state.builds, 2);
}

#[test]
fn result_replacement_and_display_loss_reject_actions_from_open_menu() {
    let mut state = State::default();
    let mut ctx = context(Occupied::Free, None);
    let labels = [None; SHORTCUT_COUNT];
    ctx.gate.result = Some(1);
    state.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    let result = state.view.revision;
    assert!(state.accepts(result, Command::ShowResult));
    ctx.gate.result = Some(2);
    state.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    assert!(!state.accepts(result, Command::ShowResult));
    assert!(state.accepts(state.view.revision, Command::ShowResult));

    ctx.gate.status = Some(Status {
        id: 8,
        is_gif: false,
        stage: Stage::Capturing,
        timer: None,
        audio: None,
    });
    ctx.gate.safe_settings = true;
    state.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    let safe = state.view.revision;
    assert!(state.accepts(safe, Command::Settings));
    ctx.gate.safe_settings = false;
    state.sync(ctx, labels, "", |_| Ok(())).unwrap();
    assert!(!state.accepts(safe, Command::Settings));
    assert!(!state.accepts(state.view.revision, Command::Settings));
}

#[test]
fn identical_inputs_skip_menu_construction_but_labels_and_warnings_refresh() {
    let mut state = State::default();
    let mut labels = [None; SHORTCUT_COUNT];
    let mut updates = 0;
    let mut ctx = context(Occupied::Free, None);
    for busy in [Occupied::Free, Occupied::Editing, Occupied::Free] {
        ctx.gate.busy = busy;
        for _ in 0..120 {
            state
                .sync(ctx.clone(), labels, "", |_| {
                    updates += 1;
                    Ok(())
                })
                .unwrap();
        }
    }
    assert_eq!((state.builds, updates), (3, 3));
    labels[0] = Some("F1");
    state.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    assert!(state.view.rows.iter().any(|r| r.label.ends_with("F1")));
    ctx.gate.status = Some(Status {
        id: 42,
        is_gif: true,
        stage: Stage::Capturing,
        timer: None,
        audio: None,
    });
    state.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    state.sync(ctx, labels, "Ошибка", |_| Ok(())).unwrap();
    assert_eq!(state.view.rows[1].label, "Ошибка");
}

#[test]
fn area_shortcut_changes_only_the_launch_hint_and_monitor_shortcut_still_stops_mp4() {
    let mut state = State::default();
    let idle = context(Occupied::Free, None);
    let mut labels = std::array::from_fn(|i| match SHORTCUTS[i].command() {
        Command::VideoArea => Some("F8"),
        Command::Video => Some("F9"),
        _ => None,
    });
    state.sync(idle.clone(), labels, "", |_| Ok(())).unwrap();
    let area = state
        .view
        .rows
        .iter()
        .find(|row| row.action == Some(Command::VideoArea))
        .unwrap();
    assert!(area.enabled);
    assert!(area.label.starts_with("Записать область"));
    assert!(area.label.ends_with("F8"));

    let active = context(
        Occupied::Free,
        Some(&Status {
            id: 1,
            is_gif: false,
            stage: Stage::Capturing,
            timer: None,
            audio: None,
        }),
    );
    state.sync(active, labels, "", |_| Ok(())).unwrap();
    let stop = state
        .view
        .rows
        .iter()
        .find(|row| row.action == Some(Command::StopVideo))
        .unwrap();
    assert!(stop.enabled);
    assert!(stop.label.ends_with("F9"));
    assert!(state.view.rows.iter().all(|row| !row.label.contains("F8")));

    let index = SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.command() == Command::VideoArea)
        .unwrap();
    labels[index] = None;
    state.sync(idle, labels, "", |_| Ok(())).unwrap();
    let area = state
        .view
        .rows
        .iter()
        .find(|row| row.action == Some(Command::VideoArea))
        .unwrap();
    assert!(area.enabled);
    assert_eq!(area.label, "Записать область");
}

#[test]
fn recording_badge_follows_live_frames_across_stop_failure_and_restart() {
    let mut menu = State::default();
    for (id, is_gif) in [(1, true), (2, false)] {
        let mut status = Status {
            id,
            is_gif,
            stage: Stage::Countdown(3),
            timer: None,
            audio: None,
        };
        for stage in [Stage::Countdown(3), Stage::Starting] {
            status.stage = stage;
            update(&mut menu, Occupied::Free, Some(&status));
            assert!(!menu.view.recording);
        }
        status.stage.started();
        for time in ["00:00", "00:01"] {
            status.timer = Some(time.into());
            update(&mut menu, Occupied::Free, Some(&status));
            assert!(menu.view.recording);
            assert!(menu.view.title.contains(time));
        }
        status.stage.stop(false);
        update(&mut menu, Occupied::Free, Some(&status));
        assert!(!menu.view.recording);
        menu.sync(
            context(Occupied::Free, None),
            [None; SHORTCUT_COUNT],
            "Ошибка сохранения",
            |_| Ok(()),
        )
        .unwrap();
        assert!(!menu.view.recording);
    }
}

#[test]
#[ignore = "release measurement of unchanged menu inputs"]
fn measure_menu_updates() {
    const N: usize = 120;
    let labels = [Some("F8"); SHORTCUT_COUNT];
    for phase in [Occupied::Free, Occupied::Editing] {
        let mut state = State::default();
        let ctx = context(phase, None);
        state.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
        for run in 0..3 {
            for cached in [run % 2 != 0, run % 2 == 0] {
                // The old editor already skipped rebuilds on pointer motion.
                // In the other windows it recomputed unchanged rows.
                state.force_build = !cached && phase != Occupied::Editing;
                let start = std::time::Instant::now();
                let before = state.builds;
                for _ in 0..N {
                    let context = std::hint::black_box(ctx.clone());
                    state
                        .sync(context, labels, "", |_| panic!("unexpected native call"))
                        .unwrap();
                }
                let elapsed = start.elapsed();
                let builds = state.builds - before;
                eprintln!(
                    "menu {phase:?} run={run} cached={cached} n={N} builds={builds} elapsed={elapsed:?}"
                );
                assert_eq!(
                    builds,
                    if cached || phase == Occupied::Editing {
                        0
                    } else {
                        N
                    }
                );
            }
        }
    }
}

#[test]
fn effects_follow_the_capture_stage_and_keep_stop_first_on_one_or_two_displays() {
    use Command::*;
    let labels = [None; SHORTCUT_COUNT];
    let mut menu = State::default();
    let mut ctx = context(Occupied::Free, None);
    ctx.show_clicks = true;
    menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    let idle = menu.view.revision;
    assert!(menu.accepts(idle, ToggleClicks) && menu.accepts(idle, ToggleHighlight));
    assert!(menu.view.rows.iter().any(|r| r.label == "GIF и видео"));
    for is_gif in [true, false] {
        for safe in [false, true] {
            ctx.gate.safe_settings = safe;
            for stage in [
                Stage::Countdown(3),
                Stage::Starting,
                Stage::Capturing,
                Stage::Finishing {
                    exit_requested: false,
                },
            ] {
                ctx.gate.status = Some(Status {
                    id: 8,
                    is_gif,
                    stage,
                    timer: None,
                    audio: None,
                });
                menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
                assert!(!menu.accepts(idle, ToggleClicks));
                let rev = menu.view.revision;
                assert_eq!(menu.accepts(rev, ToggleClicks), stage == Stage::Capturing);
                assert_eq!(
                    menu.accepts(rev, ToggleHighlight),
                    stage == Stage::Capturing
                );
                if stage != Stage::Capturing {
                    continue;
                }
                assert_eq!(menu.accepts(rev, Settings), safe);
                assert_eq!(
                    menu.view.rows[0].action,
                    Some(if is_gif { StopGif } else { StopVideo })
                );
                let rows = &menu.view.rows;
                let position = |name| rows.iter().position(|r| r.label == name).unwrap();
                let highlight = position("Подсвечивать курсор");
                let clicks = position("Показывать клики");
                assert!(position("Сейчас и для следующих записей") < highlight);
                assert!(highlight < clicks && clicks < position("Для следующего видео"));
                assert_eq!(rows[highlight].checked, Some(false));
                assert_eq!(rows[clicks].checked, Some(true));
                ctx.gate.status.as_mut().unwrap().timer = Some("00:02".into());
                menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
                assert!(menu.accepts(rev, ToggleClicks));
                ctx.highlight_cursor = true;
                menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
                assert!(!menu.accepts(rev, ToggleClicks));
                let old = menu.view.revision;
                ctx.gate.status.as_mut().unwrap().id += 1;
                menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
                assert!(!menu.accepts(old, ToggleHighlight));
                ctx.highlight_cursor = false;
            }
        }
    }
}

#[test]
fn paused_and_unavailable_effects_keep_the_saved_checkmarks() {
    let labels = [None; SHORTCUT_COUNT];
    let mut menu = State::default();
    let mut ctx = context(
        Occupied::Free,
        Some(&Status {
            id: 9,
            is_gif: true,
            stage: Stage::Capturing,
            audio: None,
            timer: None,
        }),
    );
    ctx.show_clicks = true;
    ctx.show_cursor = false;
    menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    assert!(
        menu.view
            .rows
            .iter()
            .any(|r| r.label.contains("приостановлены"))
    );
    assert!(!menu.accepts(menu.view.revision, Command::RetryClicks));
    ctx.show_cursor = true;
    ctx.clicks_unavailable = true;
    menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    assert!(menu.accepts(menu.view.revision, Command::RetryClicks));
    assert!(
        menu.view
            .rows
            .iter()
            .any(|r| r.label.contains("Клики недоступны"))
    );
    menu.profile_error = "Не удалось сохранить настройки".into();
    menu.sync(ctx.clone(), labels, "", |_| Ok(())).unwrap();
    assert_eq!(menu.view.rows[1].label, menu.profile_error);
    assert!(
        menu.view
            .rows
            .iter()
            .any(|r| r.action == Some(Command::ToggleClicks) && r.checked == Some(true))
    );
    #[cfg(target_os = "macos")]
    {
        // AppKit has optimistically cleared a checkmark a second time.
        menu.invalidate();
        let mut checked = false;
        menu.sync(ctx, labels, "", |view| {
            checked = view
                .rows
                .iter()
                .any(|r| r.action == Some(Command::ToggleClicks) && r.checked == Some(true));
            Ok(())
        })
        .unwrap();
        assert!(checked);
    }
}

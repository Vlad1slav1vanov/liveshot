use super::icons::raster_icon;
use super::*;

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn recording_at_each_screen_corner_accepts_click_enter_and_space() {
    use crate::window::controls::{Interaction, Press, editor_key, target_at};
    use crate::{capture::Capture, model::Point};
    use winit::keyboard::NamedKey;

    let mut editor = Editor::new(Capture {
        pixels: Pixmap::new(600, 400).unwrap(),
        display: None,
        selected: true,
    });
    editor.set_mode(CaptureMode::Video);
    for (x, y) in [(0., 0.), (1320., 0.), (0., 680.), (1320., 680.)] {
        let selection = Rect::from_xywh(x, y, 600., 400.);
        let bar = Toolbar::layout(
            &editor,
            selection,
            None,
            Rect::from_xywh(0., 0., 1920., 1080.).unwrap(),
            1.5,
            &[],
        );
        let targets: Vec<_> = bar.targets().collect();
        let button = targets
            .iter()
            .find(|t| t.action == Action::RecordVideo)
            .unwrap();
        let r = button.bounds;
        assert!(r.left() >= 0. && r.top() >= 0. && r.right() <= 1920. && r.bottom() <= 1080.);
        let point = Point::new(r.x() + r.width() / 2., r.y() + r.height() / 2.);
        let mut state = Interaction::default();
        let hit = target_at(&targets, point).unwrap();
        assert!(matches!(state.press(Some(hit)), Press::Control));
        assert_eq!(state.release(Some(hit.action)), Some(Action::RecordVideo));
        state.keyboard_focus(Some(Action::Command(Command::ToggleHighlight)));
        editor_key(&targets, &mut state, NamedKey::ArrowRight, false, false);
        for key in [NamedKey::Enter, NamedKey::Space] {
            assert_eq!(
                editor_key(&targets, &mut state, key, false, false),
                crate::window::KeyOutcome::Action(Action::RecordVideo)
            );
            assert_eq!(
                editor_key(&targets, &mut state, key, false, true),
                crate::window::KeyOutcome::Consumed
            );
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn video_highlight_shows_saved_and_suspended_states_and_accepts_input() {
    use crate::window::KeyOutcome;
    use crate::window::controls::{Interaction, Press, editor_key, target_at};
    use crate::{capture::Capture, model::Point};
    use winit::keyboard::NamedKey;

    let mut editor = Editor::new(Capture {
        pixels: Pixmap::new(1, 1).unwrap(),
        display: None,
        selected: true,
    });
    let toggle = Action::Command(Command::ToggleHighlight);
    for scale in [1., 1.25, 1.5, 2.] {
        for (width, height) in [(640., 360.), (1920., 1080.)] {
            let window = Rect::from_xywh(0., 0., width * scale, height * scale).unwrap();
            let selection = Rect::from_xywh(0., 0., 120. * scale, 80. * scale);
            let bar = |editor: &Editor, selection| {
                Toolbar::layout(editor, selection, None, window, scale, &[])
            };
            editor.set_mode(CaptureMode::Video);
            assert!(
                !bar(&editor, None)
                    .targets()
                    .any(|target| target.action == toggle)
            );
            for (saved, show_cursor) in [(false, true), (true, true), (true, false)] {
                editor.highlight_cursor = saved;
                editor.show_cursor = show_cursor;
                let toolbar = bar(&editor, selection);
                let button = toolbar
                    .buttons()
                    .find(|button| button.target.action == toggle)
                    .unwrap();
                assert_eq!(button.label, "Подсвечивать курсор");
                assert_eq!(button.caption.is_some(), !show_cursor);
                assert_eq!(button.selected, saved);
                let targets: Vec<_> = toolbar.targets().collect();
                let r = button.target.bounds;
                let point = Point::new(r.x() + r.width() / 2., r.y() + r.height() / 2.);
                let mut state = Interaction::default();
                let hit = target_at(&targets, point).unwrap();
                assert_eq!(hit.action, toggle);
                assert!(matches!(state.press(Some(hit)), Press::Control));
                assert_eq!(state.release(Some(hit.action)), Some(toggle));
                for input in [AudioInput::Microphone, AudioInput::System] {
                    assert!(targets.iter().any(|target| {
                        target.action == Action::Command(Command::ToggleAudio(input))
                            && target.enabled
                    }));
                }
                assert!(
                    targets
                        .iter()
                        .any(|target| target.action == Action::RecordVideo && target.enabled)
                );
                state.keyboard_focus(Some(Action::Command(Command::ToggleAudio(
                    AudioInput::System,
                ))));
                assert_eq!(
                    editor_key(&targets, &mut state, NamedKey::ArrowRight, false, false),
                    KeyOutcome::Redraw
                );
                assert_eq!(state.focus, Some(toggle));
                for key in [NamedKey::Enter, NamedKey::Space] {
                    assert_eq!(
                        editor_key(&targets, &mut state, key, false, false),
                        KeyOutcome::Action(toggle)
                    );
                }
            }
        }
    }
}

#[test]
fn move_icon_reuses_the_mask_at_each_display_scale() {
    let editor = Editor::new(crate::capture::Capture {
        pixels: Pixmap::new(600, 400).unwrap(),
        display: None,
        selected: true,
    });
    let mut icons = ToolbarIcons::default();
    for scale in [1., 1.25, 1.5, 2.] {
        let bar = Toolbar::layout(
            &editor,
            Rect::from_xywh(100., 100., 600., 400.),
            None,
            Rect::from_xywh(0., 0., 1920., 1080.).unwrap(),
            scale,
            &[],
        );
        let index = bar
            .buttons()
            .position(|b| b.target.action == TOOLS[0])
            .unwrap();
        icons.update(&bar, true);
        let image = icons.images().nth(index).unwrap().unwrap();
        assert_eq!(image.width(), (20. * scale) as u32);
        assert!(image.pixels().iter().any(|pixel| pixel.alpha() >= 230));
        let ptr = image.data().as_ptr();
        icons.update(&bar, true);
        assert_eq!(
            ptr,
            icons.images().nth(index).unwrap().unwrap().data().as_ptr()
        );
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn mode_targets_stay_fixed_with_and_without_annotations() {
    use crate::{capture::Capture, model::Point, window::controls::hit};
    use CaptureMode::{Gif, Snapshot, Video};

    for scale in [1., 1.25, 1.5, 2.] {
        let mut editor = Editor::new(Capture {
            pixels: Pixmap::new(1920, 1080).unwrap(),
            display: None,
            selected: false,
        });
        editor.press(Point::new(400., 100.), 6.);
        editor.release(Point::new(1000., 500.));
        let mut initial = None;
        let mut recording_targets = [None, None];
        for annotated in [false, true] {
            if annotated {
                editor.apply(EditAction::Tool(Tool::Arrow));
                editor.press(Point::new(500., 200.), 6.);
                editor.release(Point::new(600., 300.));
            }
            for mode in [Snapshot, Gif, Video, Snapshot] {
                editor.apply(EditAction::Mode(mode));
                let bar = Toolbar::layout(
                    &editor,
                    Rect::from_xywh(400., 100., 600., 400.),
                    None,
                    Rect::from_xywh(0., 0., 1920., 1080.).unwrap(),
                    scale,
                    &[],
                );
                let row = bar.panels[1].unwrap();
                let menu = bar.menu.unwrap();
                assert_eq!(row.width(), 328. * scale);
                assert!(menu.top() > row.bottom());
                let targets: Vec<_> = bar.targets().collect();
                let buttons: Vec<_> = targets
                    .iter()
                    .filter(|t| t.group == Some(Group::Modes))
                    .copied()
                    .collect();
                assert_eq!(buttons.len(), 3);
                let current = (row, buttons);
                assert_eq!(&current, initial.get_or_insert_with(|| current.clone()));
                for button in &current.1 {
                    let r = button.bounds;
                    let p = Point::new(r.left() + r.width() / 2., r.top() + r.height() / 2.);
                    assert_eq!(hit(&targets, p), Some(button.action));
                }
                assert!(bar.hint.is_none());
                if mode != Snapshot {
                    let baseline = &mut recording_targets[usize::from(mode == Video)];
                    assert_eq!(&targets, baseline.get_or_insert_with(|| targets.clone()));
                    let below_menu =
                        Point::new(menu.left() + menu.width() / 2., menu.bottom() + 20. * scale);
                    assert_eq!(hit(&targets, below_menu), None);
                }
                match mode {
                    Snapshot => assert_eq!(menu.left(), row.left()),
                    Gif => {
                        let tab = current.1[1].bounds;
                        assert!(
                            (menu.left() + menu.right() - tab.left() - tab.right()).abs() <= 1.
                        );
                        assert_eq!(menu.width(), 100. * scale);
                    }
                    Video => {
                        assert_eq!(menu.right(), row.right());
                        let bounds: Vec<_> = targets
                            .iter()
                            .filter(|t| t.group == Some(Group::Output))
                            .map(|t| t.bounds)
                            .collect();
                        assert_eq!(bounds.len(), 5);
                        assert_eq!(bounds[0].top(), bounds[1].top());
                        if menu.height() >= 136. * bar.scale {
                            assert!(bounds[1].bottom() < bounds[2].top());
                        } else {
                            assert_eq!(bounds[1].top(), bounds[2].top());
                        }
                        assert!(bounds[2].bottom() < bounds[3].top());
                        assert_eq!(bounds[3].top(), bounds[4].top());
                    }
                }
            }
        }
    }
}

#[test]
fn embedded_masks_render_each_requested_size() {
    let masks: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/copy.mask"));
    for size in [16, 20, 25, 28, 30, 40, 50] {
        let image = raster_icon(masks, size, true, true).unwrap();
        assert!(image.pixels().iter().any(|pixel| pixel.alpha() == 0));
        assert!(image.pixels().iter().any(|pixel| pixel.alpha() > 200));
    }
}

#[test]
fn commands_follow_platform_and_mode_in_keyboard_order() {
    use super::commands::commands;
    let snapshot = commands(CaptureMode::Snapshot, true, false);
    let labels = |items: &[Item]| items.iter().map(|item| item.label).collect::<Vec<_>>();
    assert!(snapshot.audio.is_empty());
    assert!(snapshot.actions.iter().all(|i| i.group == Group::Output));
    #[cfg(target_os = "linux")]
    {
        assert!(snapshot.modes.is_empty());
        assert_eq!(labels(snapshot.actions), ["Сохранить", ""]);
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        assert_eq!(labels(snapshot.modes), ["Снимок", "GIF", "Видео"]);
        assert!(snapshot.modes.iter().all(|i| i.group == Group::Modes));
        assert_eq!(labels(snapshot.actions), ["Копировать", "Сохранить", ""]);
        let gif = commands(CaptureMode::Gif, true, false);
        assert!(gif.audio.is_empty());
        assert_eq!(labels(gif.actions), ["", ""]);
        assert_eq!(gif.actions[0].action, Action::StartRecording);
        assert_eq!(gif.actions[1].action, Action::Close);
        assert!(gif.actions.iter().all(|i| i.group == Group::GifSetup));
        let video = commands(CaptureMode::Video, true, false);
        assert_eq!(labels(video.audio), ["Микрофон", "Системный звук"]);
        assert_eq!(labels(video.actions), ["Начать запись", "Отмена"]);
        assert!(
            video
                .audio
                .iter()
                .chain(video.actions)
                .all(|i| i.group == Group::Output)
        );
        assert_eq!(
            labels(commands(CaptureMode::Video, true, true).audio),
            ["", ""]
        );
    }
}

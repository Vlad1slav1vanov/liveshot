use super::*;

#[test]
fn switching_to_snapshot_before_selection_clears_the_panel_and_its_focus() {
    use crate::window::{KeyOutcome, Press, controls::editor_key};
    use winit::keyboard::NamedKey;

    for mode in [CaptureMode::Gif, CaptureMode::Video] {
        let mut editor = sample_editor(1120, 700);
        editor.set_mode(mode);
        let mut preview = Preview::default();
        let mut fonts = Fonts::default();
        let mut canvas = Pixmap::new(1120, 700).unwrap();
        let mut controls = Interaction::default();
        let mut targets = Vec::new();
        let mut render = |editor: &Editor, controls: &mut Interaction, targets: &mut Vec<_>| {
            preview
                .render_with_controls(
                    &mut canvas,
                    &mut fonts,
                    editor,
                    targets,
                    FrameOptions {
                        notice: "",
                        scale: 1.,
                        controls,
                        pointer: None,
                        now: Instant::now(),
                    },
                )
                .unwrap()
        };
        let snapshot = EditAction::Mode(CaptureMode::Snapshot);
        controls.keyboard_focus(Some(Action::Edit(snapshot)));
        render(&editor, &mut controls, &mut targets);
        let button = targets
            .iter()
            .find(|t| t.action == Action::Edit(snapshot))
            .unwrap();
        let point = center(button.bounds);
        assert_eq!(
            editor_key(&targets, &mut controls, NamedKey::Enter, false, false),
            KeyOutcome::Action(Action::Edit(snapshot))
        );
        editor.apply(snapshot);
        assert!(!render(&editor, &mut controls, &mut targets).full);
        assert_eq!(controls.focus, None);
        assert_eq!(controls.press(target_at(&targets, point)), Press::Canvas);

        let mut full = Pixmap::new(1120, 700).unwrap();
        Preview::default()
            .render(&mut full, &mut fonts, &editor, "", 1.)
            .unwrap();
        assert_same_pixels(&canvas, &full);
    }
}

#[test]
fn selected_mode_keeps_its_fill_while_the_neighbour_has_focus() {
    let mut editor = sample_editor(1120, 700);
    editor.set_mode(CaptureMode::Gif);
    let mut canvas = Pixmap::new(1120, 700).unwrap();
    let mut fonts = Fonts::default();
    let mut controls = Interaction::default();
    controls.keyboard_focus(Some(Action::Edit(EditAction::Mode(CaptureMode::Video))));
    for selected in [false, true] {
        if selected {
            editor.press(Point::new(100., 70.), 6.);
            editor.release(Point::new(780., 410.));
        }
        let mut preview = Preview::default();
        preview
            .render_with_controls(
                &mut canvas,
                &mut fonts,
                &editor,
                &mut Vec::new(),
                FrameOptions {
                    notice: "",
                    scale: 1.,
                    controls: &mut controls,
                    pointer: None,
                    now: Instant::now(),
                },
            )
            .unwrap();
        let mode = |m| {
            preview
                .buttons()
                .find(|b| b.target.action == Action::Edit(EditAction::Mode(m)))
                .unwrap()
        };
        let gif = mode(CaptureMode::Gif);
        let video = mode(CaptureMode::Video);
        assert!(gif.selected && !gif.visual.focused);
        assert!(video.visual.focused && !video.selected);
        let pixel =
            |r: Rect, offset: u32| canvas.pixel(center(r).x as u32, r.bottom() as u32 - offset);
        let active = gif.target.bounds;
        let focused = video.target.bounds;
        assert_ne!(pixel(active, 7), pixel(focused, 7));
        assert_eq!(pixel(active, 3), pixel(active, 7));
        assert_ne!(pixel(focused, 2), pixel(focused, 7));
        assert_ne!(pixel(focused, 2), pixel(active, 7));
        for b in preview
            .buttons()
            .filter(|b| b.target.group == Some(Group::Modes))
        {
            assert!(fonts.heading_layout(b.label, 14.).width() <= b.target.bounds.width());
        }
    }
}

#[test]
fn audio_uses_distinct_icons_without_a_stripe_in_both_layouts() {
    use crate::model::{AudioInput, Command};
    let mut fonts = Fonts::default();
    for (w, h) in [(640, 360), (1120, 700)] {
        let mut editor = sample_editor(w, h);
        editor.set_mode(CaptureMode::Video);
        editor.press(Point::new(100., 70.), 6.);
        editor.release(Point::new(500., 200.));
        let mut canvas = Pixmap::new(w, h).unwrap();
        let mut preview = Preview::default();
        for input in [AudioInput::Microphone, AudioInput::System] {
            let mut off = None;
            for enabled in [false, true] {
                editor.audio.microphone = enabled;
                editor.audio.system = enabled;
                preview
                    .render(&mut canvas, &mut fonts, &editor, "", 1.)
                    .unwrap();
                let (button, icon) = preview
                    .buttons()
                    .zip(preview.icons.images())
                    .find(|(b, _)| b.target.action == Action::Command(Command::ToggleAudio(input)))
                    .unwrap();
                assert_eq!(button.selected, enabled);
                assert_eq!(button.label.is_empty(), w == 640);
                let r = button.target.bounds;
                let x = center(r).x as u32;
                let bottom = r.bottom() as u32;
                let fill = canvas.pixel(x, bottom - 5);
                assert_eq!(canvas.pixel(x, bottom - 3), fill);
                let image = icon.unwrap();
                if let Some((ref old_icon, old_fill)) = off {
                    assert_ne!(image.data(), old_icon);
                    assert_ne!(fill, old_fill);
                } else {
                    off = Some((image.data().to_vec(), fill));
                }
            }
        }
    }
}

#[test]
fn gif_actions_follow_the_selection_and_avoid_handles_and_dimensions() {
    let panel_for = |x, y, right, bottom| {
        let mut editor = sample_editor(1120, 700);
        editor.set_mode(CaptureMode::Gif);
        editor.press(Point::new(x, y), 6.);
        editor.release(Point::new(right, bottom));
        let layout = sample_layout(&editor, 1.5);
        let panel = layout.toolbar.panels[1].unwrap();
        let menu = layout.toolbar.menu.unwrap();
        assert_eq!(layout.window.to_rect().intersect(&menu), Some(menu));
        assert!(
            layout
                .handles
                .iter()
                .flatten()
                .all(|r| r.intersect(&menu).is_none())
        );
        assert!(
            layout
                .size
                .as_ref()
                .unwrap()
                .bounds
                .intersect(&menu)
                .is_none()
        );
        assert_eq!(layout.window.to_rect().intersect(&panel), Some(panel));
        assert!(
            layout
                .handles
                .iter()
                .flatten()
                .all(|r| r.intersect(&panel).is_none())
        );
        assert!(layout.size.unwrap().bounds.intersect(&panel).is_none());
        panel
    };
    assert!(panel_for(120., 160., 780., 380.).top() > 380.);
    assert!(panel_for(120., 320., 780., 696.).bottom() < 320.);
    assert!(panel_for(120., 4., 540., 696.).left() > 540.);
    assert!(panel_for(580., 4., 1100., 696.).right() < 580.);
    panel_for(0., 0., 1120., 700.);
}

#[test]
fn gif_icons_accept_click_and_keyboard_with_localized_tooltips() {
    use crate::window::{KeyOutcome, Press, controls::editor_key};
    use std::time::Duration;
    use winit::keyboard::NamedKey;

    let mut editor = sample_editor(1120, 700);
    editor.set_mode(CaptureMode::Gif);
    editor.press(Point::new(100., 70.), 6.);
    editor.release(Point::new(780., 410.));
    let mut layout = sample_layout(&editor, 1.);
    let targets: Vec<_> = layout.targets().collect();
    let icon = |action| {
        let button = layout
            .toolbar
            .buttons()
            .find(|b| b.target.action == action)
            .unwrap();
        assert!(button.label.is_empty());
        assert_eq!(button.target.bounds.width(), button.target.bounds.height());
        button.target
    };
    let start = icon(Action::StartRecording);
    let close = icon(Action::Close);
    let mut state = Interaction::default();
    assert_eq!(state.press(Some(start)), Press::Control);
    assert_eq!(state.release(hit(&targets, center(close.bounds))), None);
    assert_eq!(state.press(Some(start)), Press::Control);
    assert_eq!(
        state.release(hit(&targets, center(start.bounds))),
        Some(Action::StartRecording)
    );

    let now = Instant::now();
    let mut fonts = Fonts::default();
    state.pointer_moved(Some(start), now, true);
    layout.update_controls(
        &mut state,
        &targets,
        Some(center(start.bounds)),
        now + Duration::from_secs(1),
        &mut fonts,
        &Default::default(),
    );
    assert_eq!(layout.tooltip.as_ref().unwrap().text, "Начать запись");
    let key = |state: &mut Interaction, key, backwards| {
        editor_key(&targets, state, key, backwards, false)
    };
    key(&mut state, NamedKey::Tab, false);
    assert_eq!(
        state.focus,
        Some(Action::Edit(EditAction::Mode(CaptureMode::Snapshot)))
    );
    key(&mut state, NamedKey::Tab, false);
    assert_eq!(
        key(&mut state, NamedKey::Enter, false),
        KeyOutcome::Action(Action::StartRecording)
    );
    key(&mut state, NamedKey::Tab, false);
    assert_eq!(
        key(&mut state, NamedKey::Space, false),
        KeyOutcome::Action(Action::Close)
    );
    layout.update_controls(
        &mut state,
        &targets,
        None,
        now,
        &mut fonts,
        &Default::default(),
    );
    assert_eq!(layout.tooltip.as_ref().unwrap().text, "Отмена · Esc");
    key(&mut state, NamedKey::Tab, true);
    assert_eq!(state.focus, Some(Action::StartRecording));
}

#[test]
fn video_menu_uses_visible_targets_and_drops_them_on_mode_change() {
    use crate::model::{AudioInput, Command};
    use crate::window::{
        Press,
        controls::{editor_key, target_at},
    };
    use winit::keyboard::NamedKey;

    let mut editor = sample_editor(1120, 700);
    editor.set_mode(CaptureMode::Video);
    editor.press(Point::new(100., 70.), 6.);
    editor.release(Point::new(780., 410.));
    let layout = sample_layout(&editor, 1.);
    let targets: Vec<_> = layout.targets().collect();
    let menu = layout.toolbar.menu.unwrap();
    let padding = Point::new(menu.left() + 1., menu.top() + 1.);
    let mut state = Interaction::default();
    assert_eq!(hit(&targets, padding), Some(Action::PanelBackground));
    assert_eq!(state.press(target_at(&targets, padding)), Press::Control);
    assert_eq!(state.release(hit(&targets, padding)), None);

    let video = Action::Edit(EditAction::Mode(CaptureMode::Video));
    let microphone = Action::Command(Command::ToggleAudio(AudioInput::Microphone));
    let system = Action::Command(Command::ToggleAudio(AudioInput::System));
    let highlight = Action::Command(Command::ToggleHighlight);
    state.keyboard_focus(Some(video));
    for (key, backwards, expected) in [
        (NamedKey::Tab, false, microphone),
        (NamedKey::ArrowRight, false, system),
        (NamedKey::ArrowRight, false, highlight),
        (NamedKey::ArrowRight, false, Action::RecordVideo),
        (NamedKey::ArrowRight, false, Action::Close),
        (NamedKey::ArrowLeft, false, Action::RecordVideo),
        (NamedKey::Tab, true, video),
    ] {
        editor_key(&targets, &mut state, key, backwards, false);
        assert_eq!(state.focus, Some(expected));
    }

    let start = targets
        .iter()
        .find(|t| t.action == Action::RecordVideo)
        .unwrap();
    let point = center(start.bounds);
    state.keyboard_focus(Some(start.action));
    assert_eq!(state.press(target_at(&targets, point)), Press::Control);
    assert_eq!(state.pressed, Some(start.action));
    editor.apply(EditAction::Mode(CaptureMode::Gif));
    let targets: Vec<_> = sample_layout(&editor, 1.).targets().collect();
    state.reconcile(&targets);
    assert_eq!((state.focus, state.pressed), (None, None));
    assert_eq!(state.release(hit(&targets, point)), None);
    for hidden in [microphone, system, highlight, Action::RecordVideo] {
        assert!(!targets.iter().any(|target| target.action == hidden));
    }
}

#[test]
fn video_start_error_notice_leaves_audio_retry_and_cancel_reachable() {
    use crate::model::{AudioInput, Command};
    use crate::window::controls::target_at;

    let mut editor = sample_editor(1120, 700);
    editor.set_mode(CaptureMode::Video);
    editor.press(Point::new(120., 260.), 6.);
    editor.release(Point::new(780., 695.));
    let row = sample_layout(&editor, 1.).toolbar.panels[1];
    editor.audio.microphone = true;
    editor.audio.system = false;
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(1120, 700).unwrap();
    let message = "Не удалось начать запись. Микрофон недоступен.";
    preview
        .render(&mut canvas, &mut Fonts::default(), &editor, message, 1.)
        .unwrap();
    let layout = preview.layout.as_ref().unwrap();
    assert_eq!(layout.toolbar.panels[1], row);
    assert_eq!(
        layout.notice.as_ref().unwrap().text.replace('\n', ""),
        message
    );
    let targets: Vec<_> = layout.targets().collect();
    let mut state = Interaction::default();
    for (action, selected) in [
        (
            Action::Command(Command::ToggleAudio(AudioInput::Microphone)),
            true,
        ),
        (
            Action::Command(Command::ToggleAudio(AudioInput::System)),
            false,
        ),
        (Action::RecordVideo, false),
        (Action::Close, false),
    ] {
        let button = layout
            .toolbar
            .buttons()
            .find(|b| b.target.action == action)
            .unwrap();
        assert_eq!(button.selected, selected);
        let point = center(button.target.bounds);
        state.press(target_at(&targets, point));
        assert_eq!(state.release(hit(&targets, point)), Some(action));
    }
}

#[test]
fn recording_actions_show_the_registered_stop_key_and_keep_the_same_selection() {
    let mut editor = sample_editor(1120, 720);
    editor.press(Point::new(124., 80.), 6.);
    editor.release(Point::new(870., 520.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(300., 330.), 6.);
    editor.release(Point::new(485., 207.));
    let mut fonts = Fonts::default();
    let mut canvas = Pixmap::new(1120, 720).unwrap();
    let mut preview = Preview {
        stop_keys: [Some("F7".into()), Some("F8".into())],
        ..Default::default()
    };
    for (mode, action, key, name) in [
        (
            CaptureMode::Gif,
            Action::StartRecording,
            "F7",
            "editor-gif.png",
        ),
        (
            CaptureMode::Video,
            Action::RecordVideo,
            "F8",
            "editor-video.png",
        ),
    ] {
        editor.apply(EditAction::Mode(mode));
        let mut state = Interaction::default();
        state.keyboard_focus(Some(action));
        preview
            .render_with_controls(
                &mut canvas,
                &mut fonts,
                &editor,
                &mut Vec::new(),
                FrameOptions {
                    notice: "",
                    scale: 1.,
                    controls: &mut state,
                    pointer: None,
                    now: Instant::now(),
                },
            )
            .unwrap();
        let layout = preview.layout.as_ref().unwrap();
        let tooltip = layout.tooltip.as_ref().unwrap();
        assert!(tooltip.text.ends_with(key));
        if mode == CaptureMode::Gif {
            let start = layout.targets().find(|t| t.action == action).unwrap();
            let dot = center(start.bounds);
            let pixel = canvas.pixel(dot.x as u32, dot.y as u32).unwrap();
            assert_eq!((pixel.red(), pixel.green(), pixel.blue()), (242, 82, 82));
        }
        assert!(
            layout.toolbar.panels[1]
                .unwrap()
                .intersect(&tooltip.bounds)
                .is_none()
        );
        assert_eq!(editor.rect, IntRect::from_xywh(124, 80, 746, 440));
        if let Ok(dir) = std::env::var("LIVESHOT_EDITOR_PREVIEWS") {
            canvas
                .save_png(std::path::Path::new(&dir).join(name))
                .unwrap();
        }
    }
}

#[test]
fn direct_and_local_entries_reuse_the_same_controls_and_hide_annotations_in_recordings() {
    use crate::model::Command;
    for (mode, start) in [
        (CaptureMode::Gif, Action::StartRecording),
        (CaptureMode::Video, Action::RecordVideo),
    ] {
        let mut editor = sample_editor(1000, 700);
        editor.set_mode(mode);
        assert!(
            sample_layout(&editor, 1.)
                .targets()
                .any(|t| t.action == start && !t.enabled)
        );
        editor.press(Point::new(80., 70.), 6.);
        editor.motion(Point::new(680., 470.));
        assert!(
            !sample_layout(&editor, 1.)
                .targets()
                .any(|t| t.action == start && t.enabled)
        );
        editor.release(Point::new(680., 470.));
        let layout = sample_layout(&editor, 1.);
        assert!(layout.targets().any(|t| t.action == start && t.enabled));
        assert_eq!(
            layout
                .targets()
                .any(|t| matches!(t.action, Action::Command(Command::ToggleAudio(_)))),
            mode == CaptureMode::Video
        );
        assert!(layout.toolbar.panels[0].is_none());
        editor.press(Point::new(680., 470.), 6.);
        editor.release(Point::new(681., 471.));
        assert_eq!(editor.rect, IntRect::from_xywh(80, 70, 601, 401));
        editor.apply(EditAction::Mode(CaptureMode::Snapshot));
        editor.apply(EditAction::Tool(Tool::Pen));
        editor.press(Point::new(250., 235.), 6.);
        editor.release(Point::new(350., 235.));
        let mut preview = Preview::default();
        let mut fonts = Fonts::default();
        let mut canvas = Pixmap::new(1000, 700).unwrap();
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        let annotated = canvas.pixel(300, 235);
        assert_ne!(annotated, editor.frame.pixels.pixel(300, 235));
        editor.apply(EditAction::Mode(mode));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        assert_eq!(canvas.pixel(300, 235), editor.frame.pixels.pixel(300, 235));
        assert!(preview.layout.as_ref().unwrap().toolbar.hint.is_none());
        editor.apply(EditAction::Mode(CaptureMode::Snapshot));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        assert_eq!(canvas.pixel(300, 235), annotated);
        editor.apply(EditAction::Undo);
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        assert_eq!(canvas.pixel(300, 235), editor.frame.pixels.pixel(300, 235));
    }
}

#[test]
fn short_gif_menu_and_tall_video_menu_open_above_the_same_row() {
    let mut editor = sample_editor(1120, 700);
    // 130 px below the selection can fit the GIF controls alone, but not video.
    editor.press(Point::new(120., 260.), 6.);
    editor.release(Point::new(780., 570.));
    let initial = sample_layout(&editor, 1.).toolbar.panels[1].unwrap();
    assert!(initial.bottom() < 260.);
    for mode in [CaptureMode::Gif, CaptureMode::Video, CaptureMode::Snapshot] {
        editor.apply(EditAction::Mode(mode));
        let layout = sample_layout(&editor, 1.);
        assert_eq!(layout.toolbar.panels[1], Some(initial));
        assert!(layout.toolbar.menu.unwrap().bottom() < initial.top());
    }
    editor.press(Point::new(780., 570.), 6.);
    editor.release(Point::new(760., 460.));
    let layout = sample_layout(&editor, 1.);
    let row = layout.toolbar.panels[1].unwrap();
    assert!(row.top() > 460.);
    assert!(layout.toolbar.menu.unwrap().top() > row.bottom());
    assert_eq!(row.right(), 760.);
}

#[test]
fn replacing_menus_repaints_the_same_pixels_as_a_fresh_frame() {
    let mut editor = sample_editor(1280, 800);
    editor.press(Point::new(210., 320.), 6.);
    editor.release(Point::new(850., 720.));
    editor.apply(EditAction::Tool(Tool::Pen));
    editor.press(Point::new(260., 340.), 6.);
    editor.release(Point::new(450., 550.));
    let mut preview = Preview::default();
    let mut fonts = Fonts::default();
    let mut canvas = Pixmap::new(1280, 800).unwrap();
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    let initial = canvas.clone();
    for mode in [CaptureMode::Video, CaptureMode::Gif, CaptureMode::Snapshot] {
        editor.apply(EditAction::Mode(mode));
        assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25).full);
    }
    assert_same_pixels(&canvas, &initial);
}

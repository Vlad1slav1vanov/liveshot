use super::*;

#[test]
fn gif_actions_follow_the_selection_and_avoid_handles_and_dimensions() {
    let panel_for = |x, y, right, bottom| {
        let mut editor = sample_editor(1120, 700);
        editor.set_mode(CaptureMode::Gif);
        editor.press(Point::new(x, y), 6.);
        editor.release(Point::new(right, bottom));
        let layout = sample_layout(&editor, 1.5);
        let panel = layout.toolbar.panels[1].unwrap();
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
    assert!(panel_for(120., 160., 780., 480.).top() > 480.);
    assert!(panel_for(120., 160., 780., 696.).bottom() < 160.);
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
fn recording_actions_show_the_registered_stop_key_and_keep_the_same_selection() {
    let mut editor = sample_editor(1120, 680);
    editor.press(Point::new(124., 80.), 6.);
    editor.release(Point::new(870., 520.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(300., 330.), 6.);
    editor.release(Point::new(485., 207.));
    let mut fonts = Fonts::default();
    let mut canvas = Pixmap::new(1120, 680).unwrap();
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
        assert_eq!(
            preview.layout.as_ref().unwrap().toolbar.hint,
            Some("Запишется живой экран без разметки")
        );
        editor.apply(EditAction::Mode(CaptureMode::Snapshot));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        assert_eq!(canvas.pixel(300, 235), annotated);
    }
}

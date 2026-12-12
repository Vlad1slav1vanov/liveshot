use super::*;

#[test]
fn palette_targets_follow_the_visible_picker_and_close_without_leaving_pixels() {
    use crate::window::PaletteAction;

    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(140., 70.), 6.);
    editor.release(Point::new(720., 380.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    editor.apply(EditAction::Color);
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    let layout = preview.layout.as_ref().unwrap();
    let palette = layout
        .palette
        .as_ref()
        .unwrap_or_else(|| panic!("no palette: {:?}", layout.occupied()));
    let hits: Vec<_> = palette.hits().collect();
    let action = Action::Palette(PaletteAction::Hex);
    let hex = hits
        .iter()
        .find(|target| target.action == action)
        .unwrap()
        .bounds;
    assert_eq!(
        hit(&hits, Point::new(hex.left() + 2., hex.top() + 2.)),
        Some(action)
    );
    editor.choose_gradient(None, Some((0.3, 0.6)));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    editor.close_palette();
    assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25).full);
}

#[test]
fn failed_automatic_action_leaves_a_readable_notice_and_a_reachable_retry() {
    let message = "Не удалось скопировать снимок. Буфер обмена занят.";
    let mut fonts = Fonts::default();
    for (w, h, scale) in [(1920, 1080, 1.), (960, 540, 1.5), (1280, 720, 2.)] {
        let mut editor = sample_editor(w, h);
        editor.press(Point::new(scale, scale), 6. * scale);
        editor.release(Point::new(501. * scale, h as f32 - 62. * scale));
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(w, h).unwrap();
        let mut controls = Interaction::default();
        controls.keyboard_focus(Some(Action::Save));
        let mut targets = Vec::new();
        let mut render = |preview: &mut Preview, canvas: &mut Pixmap, text: &str| {
            preview
                .render_with_controls(
                    canvas,
                    &mut fonts,
                    &editor,
                    &mut targets,
                    FrameOptions {
                        notice: text,
                        scale: scale.into(),
                        controls: &mut controls,
                        pointer: None,
                        now: Instant::now(),
                    },
                )
                .unwrap()
        };
        render(&mut preview, &mut canvas, "");
        let before = canvas.clone();
        assert!(!render(&mut preview, &mut canvas, message).full);
        let layout = preview.layout.as_ref().unwrap();
        let notice = layout.notice.as_ref().unwrap();
        let bounds = notice.bounds;
        assert_eq!(notice.text.replace('\n', ""), message);
        assert_eq!(layout.window.to_rect().intersect(&bounds), Some(bounds));
        assert!(
            layout
                .toolbar
                .surfaces()
                .iter()
                .flatten()
                .all(|r| r.intersect(&bounds).is_none())
        );
        assert!(
            layout
                .tooltip
                .as_ref()
                .unwrap()
                .bounds
                .intersect(&bounds)
                .is_none()
        );
        assert!(
            layout
                .handles
                .iter()
                .flatten()
                .all(|r| r.intersect(&bounds).is_none())
        );
        let save = layout.targets().find(|t| t.action == Action::Save).unwrap();
        assert!(save.enabled);
        assert_eq!(
            hit(&layout.targets().collect::<Vec<_>>(), center(bounds)),
            Some(Action::PanelBackground)
        );
        assert_ne!(before, canvas);
        let mut full = Pixmap::new(w, h).unwrap();
        render(&mut Preview::default(), &mut full, message);
        assert_same_pixels(&canvas, &full);
        render(&mut preview, &mut canvas, "");
        assert_same_pixels(&before, &canvas);
    }
}

#[test]
fn palette_and_size_badge_leave_output_actions_accessible() {
    let mut editor = sample_editor(1920, 1080);
    editor.press(Point::new(100., 100.), 6.);
    editor.release(Point::new(700., 600.));
    editor.apply(EditAction::Color);
    let layout = sample_layout(&editor, 1.);
    let palette = layout.palette.as_ref().unwrap();
    for panel in layout.toolbar.surfaces().into_iter().flatten() {
        assert!(palette.bounds.intersect(&panel).is_none());
    }
    let targets: Vec<_> = layout.targets().collect();
    let save = targets.iter().find(|t| t.action == Action::Save).unwrap();
    assert_eq!(hit(&targets, center(save.bounds)), Some(Action::Save));
    editor.close_palette();
    editor.press(Point::new(1400., 550.), 6.);
    editor.release(Point::new(1500., 1050.));
    let mut layout = sample_layout(&editor, 1.);
    let mut state = Interaction::default();
    state.keyboard_focus(Some(Action::Save));
    layout.update_controls(
        &mut state,
        &layout.targets().collect::<Vec<_>>(),
        None,
        Instant::now(),
        &mut Fonts::default(),
        &Default::default(),
    );
    let badge = layout.size.unwrap();
    assert_eq!(badge.text, "100 × 500");
    let tooltip = layout.tooltip.unwrap().bounds;
    assert!(badge.bounds.intersect(&tooltip).is_none());
    for r in layout.toolbar.surfaces().into_iter().flatten() {
        assert!(badge.bounds.intersect(&r).is_none());
        assert!(tooltip.intersect(&r).is_none());
    }
}

#[test]
fn compact_layout_keeps_buttons_and_resize_handles_usable_at_every_corner() {
    for scale in [1., 1.25, 1.5, 2.] {
        let (w, h) = ((640. * scale) as u32, (360. * scale) as u32);
        for (x, y, width, height) in [
            (0., 0., 24., 24.),
            (616., 0., 24., 24.),
            (616., 336., 24., 24.),
            (0., 336., 24., 24.),
            (1., 1., 638., 358.),
            (120., 60., 390., 100.),
        ] {
            let mut editor = sample_editor(w, h);
            editor.press(Point::new(x * scale, y * scale), 6. * scale);
            editor.release(Point::new((x + width) * scale, (y + height) * scale));
            let mut initial_row = None;
            for action in [
                EditAction::Tool(Tool::Select),
                EditAction::Color,
                EditAction::Width,
                #[cfg(any(windows, target_os = "macos"))]
                EditAction::Mode(CaptureMode::Gif),
                #[cfg(any(windows, target_os = "macos"))]
                EditAction::Mode(CaptureMode::Video),
            ] {
                editor.apply(action);
                let layout = sample_layout(&editor, scale);
                let targets: Vec<_> = layout.targets().collect();
                let row = layout.toolbar.panels[1].expect("missing action row");
                assert_eq!(*initial_row.get_or_insert(row), row);
                assert_eq!(
                    layout.toolbar.panels[0].is_some(),
                    editor.mode == CaptureMode::Snapshot
                );
                assert_eq!(
                    layout.toolbar.menu.is_some(),
                    cfg!(any(windows, target_os = "macos"))
                );
                let mut boxes: Vec<_> = layout.toolbar.surfaces().into_iter().flatten().collect();
                if action == EditAction::Color {
                    boxes.push(
                        layout
                            .palette
                            .as_ref()
                            .unwrap_or_else(|| {
                                panic!("no palette: {scale}, ({x},{y}) {:?}", layout.occupied())
                            })
                            .bounds,
                    );
                }
                if action == EditAction::Width {
                    assert!(layout.toolbar.popup.is_some());
                }
                boxes.push(layout.size.as_ref().unwrap().bounds);
                for (i, r) in boxes.iter().enumerate() {
                    assert_eq!(layout.window.to_rect().intersect(r), Some(*r));
                    assert!(
                        boxes
                            .iter()
                            .skip(i + 1)
                            .all(|other| r.intersect(other).is_none()),
                        "overlap {boxes:?} at {scale}"
                    );
                    assert!(
                        layout
                            .handles
                            .iter()
                            .flatten()
                            .all(|other| r.intersect(other).is_none()),
                        "handle blocked {r:?} by {boxes:?} at {scale}"
                    );
                }
                for button in layout.toolbar.buttons() {
                    let r = button.target.bounds;
                    assert!(r.width() >= 32. * scale && r.height() >= 32. * scale);
                    if button.target.enabled {
                        assert_eq!(hit(&targets, center(r)), Some(button.target.action));
                    }
                }
            }
        }
    }
}

#[test]
fn tooltip_and_color_control_remain_accessible_at_each_corner() {
    let mut fonts = Fonts::default();
    for (x, y) in [(0., 0.), (1320., 0.), (0., 680.), (1320., 680.)] {
        let mut editor = sample_editor(1920, 1080);
        editor.press(Point::new(x, y), 6.);
        editor.release(Point::new(x + 600., y + 400.));
        let mut layout = sample_layout(&editor, 1.25);
        let mut state = Interaction::default();
        let action = Action::Edit(EditAction::Color);
        state.keyboard_focus(Some(action));
        let targets = layout.targets().collect::<Vec<_>>();
        layout.update_controls(
            &mut state,
            &targets,
            None,
            Instant::now(),
            &mut fonts,
            &Default::default(),
        );
        let tooltip = layout.tooltip.as_ref().unwrap().bounds;
        assert_eq!(layout.window.to_rect().intersect(&tooltip), Some(tooltip));
        assert!(
            layout
                .occupied()
                .iter()
                .all(|other| other.intersect(&tooltip).is_none())
        );
        let target = targets.iter().find(|t| t.action == action).unwrap();
        assert_eq!(hit(&targets, center(target.bounds)), Some(action));
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn compact_toolbar_is_available_for_centered_selections() {
    let mut editor = sample_editor(640, 360);
    editor.press(Point::new(1., 1.), 6.);
    editor.release(Point::new(639., 359.));
    editor.apply(EditAction::Tool(Tool::Pen));
    editor.press(Point::new(300., 160.), 6.);
    editor.release(Point::new(310., 180.));
    for x in (20..300).step_by(20) {
        for y in (10..170).step_by(10) {
            editor.rect = IntRect::from_ltrb(x, y, 640 - x, 360 - y);
            let mut row = None;
            for mode in [CaptureMode::Snapshot, CaptureMode::Gif, CaptureMode::Video] {
                editor.apply(EditAction::Mode(mode));
                let layout = sample_layout(&editor, 1.);
                let bar = &layout.toolbar;
                assert_eq!(
                    *row.get_or_insert(bar.panels[1].unwrap()),
                    bar.panels[1].unwrap()
                );
                assert!(bar.menu.is_some(), "{mode:?} at {x},{y}");
                assert_eq!(
                    bar.panels[0].is_some(),
                    mode == CaptureMode::Snapshot,
                    "{mode:?} at {x},{y}"
                );
                assert!(bar.hint.is_none());
                if mode != CaptureMode::Snapshot {
                    assert_eq!(bar.surfaces().into_iter().flatten().count(), 2);
                }
                for panel in bar.surfaces().into_iter().flatten() {
                    assert!(
                        layout
                            .handles
                            .iter()
                            .flatten()
                            .all(|r| r.intersect(&panel).is_none()),
                        "at {x},{y} {mode:?} {panel:?}"
                    );
                }
            }
        }
    }
}

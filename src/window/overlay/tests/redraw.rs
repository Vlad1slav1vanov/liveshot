use super::*;
use crate::settings::ShotAction;

#[test]
fn selection_hint_moves_and_clears_without_leaving_pixels() {
    check_selection_hint(None, "Выберите область");
    #[cfg(any(windows, target_os = "macos"))]
    {
        check_selection_hint(Some(ShotAction::Copy), "Выделите область для копирования");
        check_selection_hint(
            Some(ShotAction::Save),
            "Выделите область для сохранения PNG",
        );
    }
}

fn check_selection_hint(action: Option<ShotAction>, expected: &str) {
    let mut editor = editor();
    editor.after_selection = action;
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    let first = Point::new(400., 170.);
    let edge = Point::new(859., 479.);
    let mut render = |preview: &mut Preview, editor: &Editor, pointer| {
        let render = |preview: &mut Preview, canvas: &mut Pixmap, fonts: &mut Fonts| {
            preview
                .render_with_controls(
                    canvas,
                    fonts,
                    editor,
                    &mut Vec::new(),
                    FrameOptions {
                        notice: "",
                        scale: 1.5,
                        controls: &mut Interaction::default(),
                        pointer: Some(pointer),
                        now: Instant::now(),
                    },
                )
                .unwrap()
        };
        let damage = render(preview, &mut canvas, &mut fonts);
        let mut full = Pixmap::new(860, 480).unwrap();
        render(&mut Preview::default(), &mut full, &mut fonts);
        assert_same_pixels(&canvas, &full);
        damage
    };

    assert!(render(&mut preview, &editor, first).full);
    let hint = preview.layout.as_ref().unwrap().tooltip.as_ref().unwrap();
    assert_eq!(hint.text, expected);
    assert!(hint.bounds.top() > first.y);

    for point in [
        Point::new(400., 18.),
        Point::new(0., 0.),
        Point::new(edge.x, 0.),
        Point::new(0., edge.y),
        edge,
    ] {
        assert!(!render(&mut preview, &editor, point).full);
        let layout = preview.layout.as_ref().unwrap();
        let hint = layout.tooltip.as_ref().unwrap();
        assert_eq!(hint.text, expected);
        assert_eq!(
            layout.window.to_rect().intersect(&hint.bounds),
            Some(hint.bounds)
        );
        assert!(hint.bounds.bottom() < point.y || hint.bounds.top() > point.y);
        assert!(
            layout
                .occupied()
                .iter()
                .all(|r| r.intersect(&hint.bounds).is_none())
        );
        #[cfg(any(windows, target_os = "macos"))]
        assert!(layout.toolbar.hint.is_none() && layout.targets().next().is_none());
    }

    editor.press(edge, 6.);
    assert!(!render(&mut preview, &editor, edge).full);
    assert!(preview.layout.as_ref().unwrap().tooltip.is_none());

    editor.release(edge);
    assert!(!render(&mut preview, &editor, edge).full);
    let restored = preview.layout.as_ref().unwrap();
    assert_eq!(restored.tooltip.as_ref().unwrap().text, expected);
    #[cfg(any(windows, target_os = "macos"))]
    assert!(restored.targets().next().is_none());
}

#[test]
fn loaded_size_glyphs_replace_the_initial_badge_without_reshaping_while_dragging() {
    let mut editor = sample_editor(860, 480);
    let mut preview = Preview {
        awaiting_fonts: true,
        ..Preview::default()
    };
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(150., 70.), 6.);
    editor.motion(Point::new(610., 360.));
    preview
        .render(&mut canvas, &mut fonts, &editor, "", 1.)
        .unwrap();
    assert!(preview.digits.is_none());
    assert_eq!(fonts.shaping_count, 0);
    preview.awaiting_fonts = false;
    let damage = compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert!(!damage.full);
    assert_eq!(damage.regions.len(), 1);
    let baseline = fonts.shaping_count;
    editor.motion(Point::new(629., 461.));
    preview
        .render(&mut canvas, &mut fonts, &editor, "", 1.)
        .unwrap();
    assert_eq!(fonts.shaping_count, baseline);
}

#[test]
fn icon_blending_matches_full_paint_when_clipped_at_each_edge() {
    let mut icon = Pixmap::new(20, 20).unwrap();
    for (index, rgba) in icon
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let alpha = (index % 256) as u8;
        rgba.copy_from_slice(&[alpha, alpha / 2, alpha / 3, alpha]);
    }
    let mut base = Pixmap::new(32, 32).unwrap();
    base.fill(Color::from_rgba8(32, 38, 48, 255));
    let mut expected = base.clone();
    expected.draw_pixmap(
        8,
        8,
        icon.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    for bounds in [
        IntRect::from_xywh(0, 0, 32, 32).unwrap(),
        IntRect::from_xywh(0, 20, 32, 12).unwrap(),
        IntRect::from_xywh(20, 0, 12, 32).unwrap(),
        IntRect::from_xywh(0, 0, 20, 32).unwrap(),
        IntRect::from_xywh(0, 0, 32, 20).unwrap(),
    ] {
        let mut actual = base.clone_rect(bounds).unwrap();
        Patch {
            pixels: actual.as_mut(),
            bounds,
        }
        .icon(&icon, (8, 8));
        assert_same_pixels(&actual, &expected.clone_rect(bounds).unwrap());
    }
}

#[test]
fn selection_patches_match_full_paint_in_both_directions_and_when_resized() {
    for (w, h, scale) in [(860, 480, 1.), (710, 391, 1.25)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(w, h).unwrap();
        let mut fonts = Fonts::default();
        for (start, path) in [
            (
                Point::new(121., 100.),
                [
                    Point::new(360., 230.),
                    Point::new(402., 350.),
                    Point::new(370., 470.),
                ],
            ),
            (
                Point::new(610., 330.),
                [
                    Point::new(410., 280.),
                    Point::new(191., 211.),
                    Point::new(39., 121.),
                ],
            ),
        ] {
            editor.apply(EditAction::Tool(Tool::Select));
            editor.press(start, 6.);
            for point in path {
                editor.motion(point);
                let damage = compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);
                assert!(!damage.regions.is_empty() || damage.full);
            }
            editor.release(path[2]);
            compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);

            editor.apply(EditAction::Tool(Tool::Select));
            editor.press(path[2], 6.);
            let moved = Point::new(path[2].x - 11., path[2].y - 21.);
            editor.motion(moved);
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);
            editor.release(moved);
        }
    }
}

#[test]
fn the_first_selection_reuses_the_dimmed_frame() {
    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    assert!(compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);

    editor.press(Point::new(110., 50.), 0.);
    editor.motion(Point::new(115., 60.));
    assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
}

#[test]
fn draft_patches_match_full_paint_when_drawing_and_cancelling() {
    for (w, h, scale) in [(860, 480, 1.), (710, 391, 1.25)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(w, h).unwrap();
        let mut fonts = Fonts::default();
        editor.press(Point::new(45., 32.), 6.);
        editor.release(Point::new(776., 438.));
        editor.apply(EditAction::Tool(Tool::Arrow));
        editor.press(Point::new(125., 130.), 6.);
        editor.release(Point::new(225., 195.));
        editor.apply(EditAction::Tool(Tool::Select));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);

        for tool in [Tool::Arrow, Tool::Box, Tool::Pen] {
            editor.apply(EditAction::Tool(tool));
            editor.press(Point::new(185.1, 200.6), 6.);
            editor.motion(Point::new(265.2, 178.6));
            editor.motion(Point::new(276.6, 244.1));
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);

            assert!(editor.motion(Point::new(920., 178.)));
            assert!(!editor.motion(Point::new(930., 178.)));
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);

            editor.cancel_draft();
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);
        }
    }
}

#[test]
fn release_updates_the_changed_mark_over_committed_annotations() {
    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(45., 32.), 6.);
    editor.release(Point::new(776., 438.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    for (a, b) in [
        (Point::new(130., 190.), Point::new(190., 240.)),
        (Point::new(245., 330.), Point::new(420., 160.)),
    ] {
        editor.press(a, 6.);
        editor.release(b);
    }
    editor.apply(EditAction::Tool(Tool::Select));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);

    for tool in [Tool::Arrow, Tool::Box, Tool::Pen] {
        editor.apply(EditAction::Tool(tool));
        editor.press(Point::new(150., 140.), 6.);
        editor.motion(Point::new(160., 210.));
        editor.motion(Point::new(270., 240.));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        editor.release(Point::new(289., 177.));
        assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
        editor.undo();
        assert!(compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
    }
}

#[test]
fn pen_preview_matches_full_rasterization_at_crossings_and_joins() {
    for (width, height) in [(860, 480), (710, 391)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(width, height).unwrap();
        let mut fonts = Fonts::default();
        editor.press(Point::new(25., 20.), 6.);
        editor.release(Point::new(830., 460.));
        editor.apply(EditAction::Tool(Tool::Pen));
        editor.apply(EditAction::SetWidth(5));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);

        editor.press(Point::new(388.4, 223.1), 0.);
        for i in 1..=192 {
            let t = i as f32 * 0.09;
            editor.motion(Point::new(
                388.4 + (t * 2.).sin() * 260.,
                223.1 + (t * 3.).sin() * 170.,
            ));
            if i % 4 == 0 {
                assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25).full);
            }
        }
        editor.release(Point::new(375.3, 140.1));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    }
}

#[test]
fn pen_shift_repaints_both_geometries_over_committed_marks() {
    for (width, height, scale) in [(860, 480, 1.), (710, 391, 1.25)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(width, height).unwrap();
        let mut fonts = Fonts::default();
        editor.press(Point::new(45., 32.), 6.);
        editor.release(Point::new(776., 438.));
        editor.apply(EditAction::Tool(Tool::Arrow));
        editor.press(Point::new(125., 130.), 6.);
        editor.release(Point::new(280., 245.));

        editor.apply(EditAction::Tool(Tool::Pen));
        editor.apply(EditAction::SetWidth(5));
        editor.press(Point::new(185.1, 200.6), 6.);
        editor.motion(Point::new(225.4, 330.3));
        editor.motion(Point::new(313.8, 220.1));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);

        assert!(editor.set_pen_straight(true));
        assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);
        assert!(editor.motion(Point::new(267.4, 188.5)));
        assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);
        assert!(editor.set_pen_straight(false));
        assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);

        assert!(editor.set_pen_straight(true));
        assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);
        editor.release(Point::new(404.3, 246.8));
        assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);
    }
}

#[test]
fn selection_tint_matches_tiny_skia_source_over() {
    let mut optimized = Pixmap::new(256, 256).unwrap();
    for (i, pixel) in optimized
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let alpha = (i / 256) as u8;
        let red = (i % 256) as u8;
        pixel.copy_from_slice(&[red.min(alpha), alpha - red.min(alpha), alpha, alpha]);
    }
    let mut reference = optimized.clone();
    fill_rect(
        &mut reference.as_mut(),
        Rect::from_xywh(0., 0., 256., 256.).unwrap(),
        Color::from_rgba8(12, 16, 22, 128),
    );
    shade_pixels(optimized.data_mut());
    assert_eq!(optimized, reference);
}

#[test]
fn theme_switch_repaints_visible_controls_and_keeps_source_pixels() {
    let mut editor = sample_editor(1120, 720);
    editor.press(Point::new(124., 80.), 6.);
    editor.release(Point::new(870., 520.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(300., 330.), 6.);
    editor.release(Point::new(485., 207.));
    let mut fonts = Fonts::default();
    let original = editor.export(&mut fonts).unwrap();
    let mut canvas = Pixmap::new(1120, 720).unwrap();
    let mut preview = Preview::default();
    let mut state = Interaction::default();
    state.keyboard_focus(Some(Action::Edit(EditAction::Tool(Tool::Pen))));
    let mut previous = None;
    for light in [false, true] {
        preview.light = light;
        let damage = preview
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
        assert!(damage.full);
        assert_eq!(original, editor.export(&mut fonts).unwrap());
        if let Some(old) = previous {
            assert_ne!(old, canvas);
        }
        previous = Some(canvas.clone());
        if let Ok(dir) = std::env::var("LIVESHOT_EDITOR_PREVIEWS") {
            canvas
                .save_png(std::path::Path::new(&dir).join(if light {
                    "editor-light.png"
                } else {
                    "editor-dark.png"
                }))
                .unwrap();
        }
    }
}

#[test]
fn long_pen_matches_full_paint_at_3600_points_and_after_resizing() {
    let mut scene = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    scene.press(Point::new(25., 20.), 6.);
    scene.release(Point::new(830., 460.));
    scene.apply(EditAction::Tool(Tool::Pen));
    scene.apply(EditAction::SetWidth(5));
    compare(&mut preview, &mut canvas, &mut fonts, &scene, 1.);
    let at = |i| {
        let t = i as f32 * 0.005;
        Point::new(388.4 + (t * 2.).sin() * 260., 223.1 + (t * 3.).sin() * 170.)
    };
    scene.press(at(0), 0.);
    for i in 1..3600 {
        assert!(scene.motion(at(i)));
        if matches!(i, 900 | 1800 | 2700 | 3599) {
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &scene, 1.).full);
        }
    }
    let mut resized = Pixmap::new(710, 391).unwrap();
    assert!(compare(&mut preview, &mut resized, &mut fonts, &scene, 1.25).full);
    scene.release(at(3599));
    compare(&mut preview, &mut resized, &mut fonts, &scene, 1.25);
}
